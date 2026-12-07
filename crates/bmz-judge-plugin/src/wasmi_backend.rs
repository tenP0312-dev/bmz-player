use bmz_core::lane::LANE_COUNT;
use wasmi::{
    CompilationMode, Config, Engine, Extern, ExternType, Instance, Linker, Memory, Module, Store,
    StoreLimits, StoreLimitsBuilder, TypedFunc,
};

use crate::abi::{
    self, ABI_VERSION, Event, HOST_INFO_BYTES, MAX_EDGES, MAX_IO_LEN, MIN_IO_LEN,
    PROFILE_AREA_BYTES, REQUEST_OFFSET, RESPONSE_HEADER_BYTES, RESPONSE_OFFSET, Response,
    RuleProfile,
};
use crate::{JudgePlugin, JudgeRuntime, Limits, PluginError};

const EXPORT_MEMORY: &str = "memory";
const EXPORT_ABI_VERSION: &str = "bmz_abi_version";
const EXPORT_IO_PTR: &str = "bmz_io_ptr";
const EXPORT_IO_LEN: &str = "bmz_io_len";
const EXPORT_INIT: &str = "bmz_init";
const EXPORT_EVENT: &str = "bmz_event";

/// wasmi で動かす実装。
#[derive(Debug, Clone, Default)]
pub struct WasmiRuntime {
    pub limits: Limits,
}

impl WasmiRuntime {
    pub fn new(limits: Limits) -> Self {
        Self { limits }
    }
}

impl JudgeRuntime for WasmiRuntime {
    fn load(&self, wasm: &[u8]) -> Result<Box<dyn JudgePlugin>, PluginError> {
        Ok(Box::new(WasmiPlugin::load(wasm, self.limits)?))
    }
}

struct Running {
    store: Store<StoreLimits>,
    memory: Memory,
    event_fn: TypedFunc<(), i32>,
    io_ptr: usize,
}

struct WasmiPlugin {
    engine: Engine,
    module: Module,
    limits: Limits,
    profile: RuleProfile,
    running: Running,
    poisoned: bool,
    last_fuel: u64,
}

fn engine() -> Engine {
    let mut config = Config::default();
    config
        .consume_fuel(true)
        // 全部を最初に翻訳する。遅延翻訳だと、最初の呼び出しだけ fuel が増えてしまう。
        .compilation_mode(CompilationMode::Eager)
        .ignore_custom_sections(true)
        .wasm_multi_memory(false)
        .wasm_custom_page_sizes(false)
        .wasm_tail_call(false)
        .wasm_wide_arithmetic(false);
    Engine::new(&config)
}

impl WasmiPlugin {
    fn load(wasm: &[u8], limits: Limits) -> Result<Self, PluginError> {
        if wasm.len() > limits.max_module_bytes {
            return Err(PluginError::ModuleTooLarge {
                size: wasm.len(),
                limit: limits.max_module_bytes,
            });
        }
        let engine = engine();
        let module =
            Module::new(&engine, wasm).map_err(|e| PluginError::InvalidModule(e.to_string()))?;
        if let Some(import) = module.imports().next() {
            return Err(PluginError::ImportNotAllowed {
                module: import.module().to_string(),
                name: import.name().to_string(),
            });
        }
        for (name, want_func) in [
            (EXPORT_MEMORY, false),
            (EXPORT_ABI_VERSION, true),
            (EXPORT_IO_PTR, true),
            (EXPORT_IO_LEN, true),
            (EXPORT_INIT, true),
            (EXPORT_EVENT, true),
        ] {
            let export = module
                .exports()
                .find(|e| e.name() == name)
                .ok_or(PluginError::MissingExport(name))?;
            let ok = match export.ty() {
                ExternType::Func(_) => want_func,
                ExternType::Memory(_) => !want_func,
                _ => false,
            };
            if !ok {
                return Err(PluginError::WrongExportType(name));
            }
        }
        let (running, profile, fuel) = instantiate(&engine, &module, &limits)?;
        Ok(Self { engine, module, limits, profile, running, poisoned: false, last_fuel: fuel })
    }
}

fn map_err(e: wasmi::Error) -> PluginError {
    use wasmi::TrapCode;
    match e.as_trap_code() {
        Some(TrapCode::OutOfFuel) => PluginError::OutOfFuel,
        Some(TrapCode::GrowthOperationLimited) => PluginError::MemoryLimit,
        _ => PluginError::Trap(e.to_string()),
    }
}

fn typed<P, R>(
    instance: &Instance,
    store: &Store<StoreLimits>,
    name: &'static str,
) -> Result<TypedFunc<P, R>, PluginError>
where
    P: wasmi::WasmParams,
    R: wasmi::WasmResults,
{
    match instance.get_export(store, name) {
        None => Err(PluginError::MissingExport(name)),
        Some(Extern::Func(f)) => f.typed(store).map_err(|_| PluginError::WrongExportType(name)),
        Some(_) => Err(PluginError::WrongExportType(name)),
    }
}

fn instantiate(
    engine: &Engine,
    module: &Module,
    limits: &Limits,
) -> Result<(Running, RuleProfile, u64), PluginError> {
    let store_limits = StoreLimitsBuilder::new()
        .memory_size(limits.max_memory_bytes)
        .table_elements(limits.max_table_elements)
        .instances(1)
        .memories(1)
        .tables(1)
        .build();
    let mut store = Store::new(engine, store_limits);
    store.limiter(|l| l);
    store.set_fuel(limits.init_fuel).map_err(map_err)?;
    let linker = Linker::<StoreLimits>::new(engine);
    let instance = linker.instantiate_and_start(&mut store, module).map_err(|e| {
        // 最初の線形メモリが上限より大きいと、ここで断られる。
        let text = e.to_string();
        match map_err(e) {
            PluginError::Trap(_) if text.contains("limit") || text.contains("memory") => {
                PluginError::MemoryLimit
            }
            other => other,
        }
    })?;

    let version = typed::<(), i32>(&instance, &store, EXPORT_ABI_VERSION)?
        .call(&mut store, ())
        .map_err(map_err)?;
    if version != ABI_VERSION {
        return Err(PluginError::AbiVersionMismatch { host: ABI_VERSION, plugin: version });
    }
    let io_ptr = typed::<(), i32>(&instance, &store, EXPORT_IO_PTR)?
        .call(&mut store, ())
        .map_err(map_err)?;
    let io_len = typed::<(), i32>(&instance, &store, EXPORT_IO_LEN)?
        .call(&mut store, ())
        .map_err(map_err)?;
    let memory = instance
        .get_memory(&store, EXPORT_MEMORY)
        .ok_or(PluginError::WrongExportType(EXPORT_MEMORY))?;
    let (io_ptr, io_len) = match (usize::try_from(io_ptr), usize::try_from(io_len)) {
        (Ok(p), Ok(l)) => (p, l),
        _ => return Err(PluginError::BadIoBuffer("negative pointer or length")),
    };
    if !(MIN_IO_LEN..=MAX_IO_LEN).contains(&io_len) {
        return Err(PluginError::BadIoBuffer("bmz_io_len must be 2048..=65536"));
    }
    if io_ptr.checked_add(io_len).is_none_or(|end| end > memory.data_size(&store)) {
        return Err(PluginError::BadIoBuffer("io buffer is outside the memory"));
    }

    // bmz_init：ホストの情報を渡し、プロファイルを受け取る。
    let mut info = [0u8; HOST_INFO_BYTES];
    info[0..4].copy_from_slice(&ABI_VERSION.to_le_bytes());
    info[4..8].copy_from_slice(&(LANE_COUNT as u32).to_le_bytes());
    memory
        .write(&mut store, io_ptr + REQUEST_OFFSET, &info)
        .map_err(|e| PluginError::Trap(e.to_string()))?;
    let status =
        typed::<(), i32>(&instance, &store, EXPORT_INIT)?.call(&mut store, ()).map_err(map_err)?;
    if status != 0 {
        return Err(PluginError::PluginStatus(status));
    }
    let mut bytes = [0u8; PROFILE_AREA_BYTES];
    memory
        .read(&store, io_ptr + RESPONSE_OFFSET, &mut bytes)
        .map_err(|e| PluginError::Trap(e.to_string()))?;
    let profile = RuleProfile::decode(&bytes)?;
    let used = limits.init_fuel.saturating_sub(store.get_fuel().map_err(map_err)?);
    let event_fn = typed::<(), i32>(&instance, &store, EXPORT_EVENT)?;
    Ok((Running { store, memory, event_fn, io_ptr }, profile, used))
}

impl JudgePlugin for WasmiPlugin {
    fn profile(&self) -> &RuleProfile {
        &self.profile
    }

    fn call(&mut self, event: &Event) -> Result<Response, PluginError> {
        if self.poisoned {
            return Err(PluginError::Poisoned);
        }
        let request = event.encode()?;
        let r = &mut self.running;
        let result = (|| {
            r.memory
                .write(&mut r.store, r.io_ptr + REQUEST_OFFSET, &request)
                .map_err(|e| PluginError::Trap(e.to_string()))?;
            r.store.set_fuel(self.limits.call_fuel).map_err(map_err)?;
            let status = r.event_fn.call(&mut r.store, ()).map_err(map_err);
            self.last_fuel = self.limits.call_fuel.saturating_sub(r.store.get_fuel().unwrap_or(0));
            let status = status?;
            if status != 0 {
                return Err(PluginError::PluginStatus(status));
            }
            let mut bytes = [0u8; RESPONSE_HEADER_BYTES + MAX_EDGES * abi::EDGE_BYTES];
            r.memory
                .read(&r.store, r.io_ptr + RESPONSE_OFFSET, &mut bytes)
                .map_err(|e| PluginError::Trap(e.to_string()))?;
            Response::decode(&bytes, event)
        })();
        if matches!(
            result,
            Err(PluginError::OutOfFuel | PluginError::MemoryLimit | PluginError::Trap(_))
        ) {
            self.poisoned = true;
        }
        result
    }

    fn reset(&mut self) -> Result<(), PluginError> {
        let (running, profile, fuel) = instantiate(&self.engine, &self.module, &self.limits)?;
        if profile != self.profile {
            return Err(PluginError::InvalidProfile("profile changed after reset"));
        }
        self.running = running;
        self.poisoned = false;
        self.last_fuel = fuel;
        Ok(())
    }

    fn last_call_fuel(&self) -> u64 {
        self.last_fuel
    }
}
