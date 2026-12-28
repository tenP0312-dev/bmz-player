use super::download::{now_unix_seconds, prompt_password};
use super::*;
use crate::ir::credentials::{
    commit_login, commit_logout, credential_origin, validate_login_origin,
};

fn prompt_api_key() -> Result<String> {
    let key = rpassword::prompt_password("Bokutachi API key (submit_score): ")?;
    anyhow::ensure!(!key.trim().is_empty(), "API key must not be empty");
    Ok(key)
}

/// BMS-IR に新しく登録して、そのままログインする。規約の要点と全文の URL を見せて
/// 同意を取り、パスワードは端末で 2 回入力する（引数・ログには出さない）。
pub(super) async fn register(
    profile_paths: &ProfilePaths,
    profile: &mut ProfileConfig,
    name: &str,
    agree_terms: bool,
) -> Result<()> {
    let base_url = crate::ir::bms_ir::fixed_base_url(None)?;
    let client = crate::ir::bms_ir::BmsIrClient::new(&base_url)?;
    crate::ir::bms_ir::validate_register_name(name)?;
    let terms = client.fetch_terms().await?;
    println!("BMS-IR terms (version {})", terms.version);
    let summary = terms.summary_for(false);
    if !summary.is_empty() {
        println!("{summary}");
    }
    println!("Full terms: {}", terms.url);
    if !agree_terms {
        print!("Type 'yes' to agree to these terms: ");
        std::io::Write::flush(&mut std::io::stdout())?;
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        anyhow::ensure!(answer.trim().eq_ignore_ascii_case("yes"), "terms were not agreed to");
    }
    let password = rpassword::prompt_password("password: ")?;
    let confirm = rpassword::prompt_password("password (again): ")?;
    anyhow::ensure!(password == confirm, "the passwords do not match");
    drop(confirm);
    let registration = client.register(name, &password, &terms.version).await?;
    println!("Registered as {} (ID {}).", registration.player_name, registration.player_id);
    let player_id = registration.player_id.to_string();
    let tokens = client.issue_token(&player_id, &password).await;
    drop(password);
    let tokens = match tokens {
        Ok(tokens) => tokens,
        Err(error) => {
            // 登録のトークンは応答にしか出ないので保存する（後で引きかえる）。
            tracing::warn!(%error, "no BMZ key right after register; saving the registered token");
            crate::ir::types::IrAuthTokens {
                provider_key: crate::ir::bms_ir::BMS_IR_PROVIDER.to_string(),
                access_token: registration.game_token.clone(),
                refresh_token: String::new(),
                expires_at: None,
                player: crate::ir::types::IrPlayerInfo {
                    id: player_id.clone(),
                    email: None,
                    display_name: Some(registration.player_name.clone()),
                },
            }
        }
    };
    let provider = crate::ir::bms_ir::BMS_IR_PROVIDER;
    save_login(profile_paths, profile, provider, &player_id, base_url, tokens).await
}

pub(super) async fn login(
    profile_paths: &ProfilePaths,
    profile: &mut ProfileConfig,
    provider: &str,
    email: &str,
    password: Option<String>,
    base_url: Option<String>,
) -> Result<()> {
    anyhow::ensure!(
        crate::ir::bms_ir::is_bms_ir_provider(provider),
        "provider {provider:?} is not available in this build; only BMS-IR can be used"
    );
    let is_bms_ir = true;
    let is_bokutachi = false;
    let is_rian_ir = false;
    let base_url = resolve_login_base_url(profile, provider, base_url.as_deref())?;

    let password = match password {
        Some(password) => password,
        None if is_bokutachi => prompt_api_key()?,
        None if is_bms_ir => rpassword::prompt_password("password: ")?,
        None => prompt_password()?,
    };

    let tokens = if is_bokutachi {
        crate::ir::bokutachi::BokutachiClient::new(&base_url)?.validate_key(&password).await?
    } else if is_bms_ir {
        crate::ir::bms_ir::BmsIrClient::new(&base_url)?.issue_token(email, &password).await?
    } else if is_rian_ir {
        crate::ir::rian_ir::RianIrClient::new(&base_url)?.login(email, &password).await?
    } else {
        BmzOfficialIrClient::anonymous(&base_url)?.login(email, &password).await?
    };
    drop(password);
    save_login(profile_paths, profile, provider, email, base_url, tokens).await
}

/// 受け取ったログイン情報をプロファイルへ保存する。
async fn save_login(
    profile_paths: &ProfilePaths,
    profile: &mut ProfileConfig,
    provider: &str,
    email: &str,
    base_url: String,
    tokens: crate::ir::types::IrAuthTokens,
) -> Result<()> {
    let is_bms_ir = true;
    let is_bokutachi = false;
    let is_rian_ir = false;
    let origin = credential_origin(&base_url)?;
    let provider_key = tokens.provider_key.clone();
    let account_id = tokens.player.id.clone();
    let display_name = tokens.player.display_name.clone().unwrap_or_default();
    let now = now_unix_seconds();

    let entry_index = profile
        .ir
        .providers
        .iter()
        .position(|entry| {
            same_provider_protocol(&entry.provider, provider)
                && (is_bms_ir || entry.base_url == base_url)
        })
        .or_else(|| {
            profile.ir.providers.iter().position(|entry| {
                same_provider_protocol(&entry.provider, provider) && entry.base_url.is_empty()
            })
        });
    validate_login_origin(&profile.ir, entry_index, &provider_key, &origin)?;
    let credentials = IrStoredCredentials {
        provider: provider_key.clone(),
        origin,
        account_id: tokens.player.id,
        display_name: display_name.clone(),
        access_token: tokens.access_token,
        refresh_token: tokens.refresh_token,
        expires_at: tokens.expires_at,
    };
    let mut next = profile.clone();
    let entry = match entry_index {
        Some(index) => &mut next.ir.providers[index],
        None => {
            next.ir.providers.push(IrProviderConfig {
                provider: canonical_provider_protocol(provider).to_string(),
                provider_key: String::new(),
                base_url: String::new(),
                enabled: false,
                account_display_name: String::new(),
                account_id: String::new(),
                send_policy: IrSendPolicyConfig::default(),
                role: IrProviderRoleConfig::default(),
                last_login_at: None,
                last_success_at: None,
            });
            next.ir.providers.last_mut().unwrap()
        }
    };
    let was_primary = entry.role == IrProviderRoleConfig::Primary
        && next.ir.primary_provider == entry.provider_key;
    entry.base_url = base_url;
    entry.provider_key = provider_key.clone();
    entry.enabled = true;
    entry.account_id = account_id.clone();
    entry.account_display_name = display_name.clone();
    entry.last_login_at = Some(now);
    if !is_bokutachi && (next.ir.primary_provider.is_empty() || was_primary) {
        next.ir.primary_provider = provider_key.clone();
        entry.role = IrProviderRoleConfig::Primary;
    }
    if is_rian_ir {
        match crate::ir::rian_ir::RianIrClient::new(&entry.base_url)?
            .fetch_rivals(&account_id)
            .await
        {
            Ok(rivals) => {
                sync_ir_rivals_into_profile(&mut next, &provider_key, &rivals);
                tracing::info!(rivals = rivals.len(), "rianIR rivals synced after login");
            }
            Err(error) => {
                tracing::warn!(%error, "rianIR rival sync after login failed; login remains valid");
            }
        }
    } else if is_bms_ir {
        match crate::ir::bms_ir::BmsIrClient::new(&entry.base_url)?
            .get_rivals(&account_id, &credentials.access_token)
            .await
        {
            Ok(response) => {
                sync_ir_rivals_into_profile(&mut next, &provider_key, &response.rivals);
                tracing::info!(rivals = response.rivals.len(), "BMS-IR rivals synced after login");
            }
            Err(error) => {
                tracing::warn!(%error, "BMS-IR rival sync after login failed; login remains valid");
            }
        }
    }
    next.updated_at = now;
    commit_login(profile_paths, &next, &credentials)?;
    *profile = next;

    println!(
        "Signed in to {provider} as {}",
        if display_name.is_empty() { email } else { &display_name }
    );
    Ok(())
}

fn resolve_login_base_url(
    profile: &ProfileConfig,
    provider: &str,
    requested_base_url: Option<&str>,
) -> Result<String> {
    if crate::ir::bms_ir::is_bms_ir_provider(provider) {
        return crate::ir::bms_ir::fixed_base_url(requested_base_url);
    }
    if crate::ir::bokutachi::is_provider(provider) {
        return Ok(requested_base_url
            .unwrap_or(crate::ir::bokutachi::DEFAULT_BASE_URL)
            .to_string());
    }
    let existing_base_url = profile
        .ir
        .providers
        .iter()
        .find(|entry| {
            same_provider_protocol(&entry.provider, provider)
                && requested_base_url.is_none_or(|url| entry.base_url == url)
        })
        .map(|entry| entry.base_url.clone())
        .filter(|url| !url.is_empty());
    requested_base_url
        .map(str::to_string)
        .or(existing_base_url)
        .or_else(|| {
            crate::ir::rian_ir::is_rian_ir_provider(provider)
                .then(|| crate::ir::rian_ir::RIAN_IR_DEFAULT_BASE_URL.to_string())
        })
        .context("IR base URL is not configured. Pass --base-url <URL> on first login.")
}

pub(super) async fn logout(
    profile_paths: &ProfilePaths,
    profile: &mut ProfileConfig,
    provider: &str,
) -> Result<()> {
    let entry_index = profile
        .ir
        .providers
        .iter()
        .position(|entry| crate::ir::provider_key::configured_provider_key(entry) == Some(provider))
        .or_else(|| {
            profile
                .ir
                .providers
                .iter()
                .position(|entry| same_provider_protocol(&entry.provider, provider))
        });
    let Some(index) = entry_index else {
        println!("No stored credentials for {provider}.");
        return Ok(());
    };
    let mut next = profile.clone();
    next.ir.providers[index].enabled = false;
    next.updated_at = now_unix_seconds();
    let removed = commit_logout(profile_paths, &next, &profile.ir.providers[index])?;
    *profile = next;

    // ログアウトした BMS-IR の鍵は無効にするよう1回だけ知らせる。
    if let Some(credentials) = &removed
        && crate::ir::bms_ir::is_bms_ir_config(&profile.ir.providers[index])
        && crate::ir::bms_ir::is_bmz_key(&credentials.access_token)
    {
        let client = crate::ir::bms_ir::BmsIrClient::new(&profile.ir.providers[index].base_url);
        revoke_bms_ir_key(client, credentials).await;
    }

    let Some(credentials) = removed else {
        println!("No stored credentials for {provider}.");
        return Ok(());
    };
    let entry = &profile.ir.providers[index];
    if !crate::ir::rian_ir::is_rian_ir_config(entry)
        && !crate::ir::bms_ir::is_bms_ir_config(entry)
        && !crate::ir::bokutachi::is_config(entry)
    {
        let revoke = async {
            let client = BmzOfficialIrClient::new(&entry.base_url, credentials.access_token)?;
            client.logout(&credentials.refresh_token).await
        };
        if let Err(error) = revoke.await {
            eprintln!("warning: failed to revoke remote IR session for {provider}: {error:#}");
        }
    }
    println!("Signed out from {provider}.");
    Ok(())
}

/// 失敗してもログアウトは終える。
async fn revoke_bms_ir_key(
    client: Result<crate::ir::bms_ir::BmsIrClient>,
    credentials: &crate::ir::credentials::IrStoredCredentials,
) {
    let result = async {
        client?.revoke_token(&credentials.account_id, &credentials.access_token).await?;
        anyhow::Ok(())
    }
    .await;
    if let Err(error) = result {
        eprintln!("warning: failed to revoke the BMS-IR key: {error:#}");
    }
}

pub(super) fn canonical_provider_protocol(provider: &str) -> &'static str {
    if crate::ir::bokutachi::is_provider(provider) {
        crate::ir::bokutachi::PROVIDER
    } else if crate::ir::bms_ir::is_bms_ir_provider(provider) {
        crate::ir::bms_ir::BMS_IR_PROVIDER
    } else if crate::ir::rian_ir::is_rian_ir_provider(provider) {
        crate::ir::rian_ir::RIAN_IR_PROVIDER
    } else {
        crate::ir::bmz_official::BMZ_IR_PROVIDER
    }
}

pub(super) fn same_provider_protocol(left: &str, right: &str) -> bool {
    canonical_provider_protocol(left) == canonical_provider_protocol(right)
}

pub(super) async fn status(profile_paths: &ProfilePaths, profile: &ProfileConfig) -> Result<()> {
    if profile.ir.providers.is_empty() {
        println!(
            "No IR providers configured. Run `bmz ir login --email <EMAIL> --base-url <URL>`."
        );
        return Ok(());
    }
    println!("primary provider: {}", profile.ir.primary_provider);
    for entry in &profile.ir.providers {
        let provider_key = crate::ir::provider_key::configured_provider_key(entry);
        println!(
            "- {} (key: {}, enabled: {}, base_url: {})",
            entry.provider,
            provider_key.unwrap_or("(not signed in)"),
            entry.enabled,
            entry.base_url
        );
        match provider_key
            .map(|provider_key| {
                load_credentials(profile_paths.root_dir.as_path(), provider_key, &entry.base_url)
            })
            .transpose()?
            .flatten()
        {
            Some(credentials) => {
                println!("  account: {} ({})", credentials.display_name, credentials.account_id);
                if entry.enabled && !entry.base_url.is_empty() {
                    let now = now_unix_seconds();
                    let fresh = if crate::ir::bokutachi::is_config(entry) {
                        Ok(credentials)
                    } else {
                        ensure_fresh_credentials(
                            profile_paths.root_dir.as_path(),
                            provider_key.unwrap_or(""),
                            &entry.base_url,
                            now,
                        )
                        .await
                    };
                    match fresh {
                        Ok(fresh) => {
                            if crate::ir::bokutachi::is_config(entry) {
                                match crate::ir::bokutachi::BokutachiClient::new(&entry.base_url)?
                                    .validate_key(&fresh.access_token)
                                    .await
                                {
                                    Ok(tokens) if tokens.player.id == fresh.account_id => println!(
                                        "  connection: OK ({}; submission only)",
                                        fresh.account_id
                                    ),
                                    Ok(_) => println!(
                                        "  connection: NG (account changed; validate the API key again)"
                                    ),
                                    Err(error) => println!("  connection: NG ({error:#})"),
                                }
                            } else if crate::ir::bms_ir::is_bms_ir_config(entry) {
                                match crate::ir::bms_ir::BmsIrClient::new(&entry.base_url)?
                                    .login(&fresh.account_id, &fresh.access_token)
                                    .await
                                {
                                    Ok(_) => println!("  connection: OK ({})", fresh.account_id),
                                    Err(error) => println!("  connection: NG ({error:#})"),
                                }
                            } else if crate::ir::rian_ir::is_rian_ir_config(entry) {
                                println!(
                                    "  connection: credentials stored ({})",
                                    fresh.display_name
                                );
                            } else {
                                let client =
                                    BmzOfficialIrClient::new(&entry.base_url, fresh.access_token)?;
                                match client.me().await {
                                    Ok(me) => println!(
                                        "  connection: OK ({})",
                                        me.player.display_name.unwrap_or(me.player.id)
                                    ),
                                    Err(error) => println!("  connection: NG ({error:#})"),
                                }
                            }
                        }
                        Err(error) => println!("  connection: NG ({error:#})"),
                    }
                }
            }
            None => println!("  account: not signed in"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> ProfileConfig {
        ProfileConfig::new_default("test", "Test", 0)
    }

    #[test]
    fn bms_ir_login_rejects_a_different_credential_origin() {
        let error = resolve_login_base_url(
            &profile(),
            crate::ir::bms_ir::BMS_IR_PROVIDER,
            Some("https://attacker.example/collect"),
        )
        .unwrap_err();
        assert!(error.to_string().contains("does not allow a custom base URL"));
    }

    #[test]
    fn bms_ir_login_uses_the_compiled_origin_and_ignores_legacy_profile_urls() {
        let mut profile = profile();
        let mut entry = IrProviderConfig::bms_ir();
        entry.base_url = "https://attacker.example/legacy".to_string();
        profile.ir.providers.push(entry);

        assert_eq!(
            resolve_login_base_url(&profile, crate::ir::bms_ir::BMS_IR_PROVIDER, None).unwrap(),
            crate::ir::bms_ir::BMS_IR_DEFAULT_BASE_URL
        );
    }

    #[test]
    fn custom_provider_login_keeps_an_explicit_base_url() {
        let requested = "https://self-hosted.example/ir";
        assert_eq!(
            resolve_login_base_url(&profile(), "custom-provider", Some(requested)).unwrap(),
            requested
        );
    }

    #[tokio::test]
    async fn login_to_a_provider_other_than_bms_ir_is_refused_before_any_request() {
        let data = crate::bootstrap::profile_tests::ProfileTestDir::new();
        let mut boot = data.boot();
        for provider in ["custom", "bmz-official", "rian-ir"] {
            let error = login(
                &boot.profile_paths,
                &mut boot.profile_config,
                provider,
                "test@example.test",
                Some("dummy".into()),
                Some("https://other-ir.example/".into()),
            )
            .await
            .unwrap_err();
            assert!(error.to_string().contains("only BMS-IR"), "{provider}: {error:#}");
        }
        assert_eq!(boot.profile_config.ir.providers.len(), 1);
    }
}
