use super::*;

fn render_frames(renderer: &mut Renderer, frames: usize) -> (bool, u32) {
    let mut supported = false;
    let mut samples = 0;
    for _ in 0..frames {
        renderer.last_plan =
            Some(DrawPlan { clear: Color::rgb(0.0, 0.0, 0.0), commands: vec![sample_rect()] });
        renderer.render_last_plan().unwrap();
        let timings = renderer.last_frame_timings.unwrap();
        supported |= timings.gpu_timing_supported;
        samples += timings.gpu_samples;
        // テストだけは submit の完了を待ち、次の frame で結果を受け取れるようにする。
        let gpu = renderer.gpu.as_ref().unwrap();
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    }
    (supported, samples)
}

#[test]
#[ignore = "requires an offscreen GPU adapter"]
fn gpu_timing_creates_queries_only_while_enabled() {
    let mut renderer = Renderer::default();
    renderer.attach_offscreen(SurfaceSize { width: 64, height: 36 }).unwrap();

    assert_eq!(render_frames(&mut renderer, 2), (false, 0));
    assert!(renderer.gpu.as_ref().unwrap().gpu_timer.is_none());

    renderer.set_gpu_timing_enabled(true);
    let (supported, samples) = render_frames(&mut renderer, 8);
    assert_eq!(renderer.gpu.as_ref().unwrap().gpu_timer.is_some(), supported);
    // 非対応の adapter では query を作らず、結果も届かない。
    assert_eq!(samples > 0, supported, "samples: {samples}");

    renderer.set_gpu_timing_enabled(false);
    assert_eq!(render_frames(&mut renderer, 2), (false, 0));
    assert!(renderer.gpu.as_ref().unwrap().gpu_timer.is_none());
}
