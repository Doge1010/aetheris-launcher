//! Manual live-network smoke test for modpack search, version listing, and install.
//! Run with: cargo run -p launcher-core --example live_modpack

use std::sync::Arc;

use launcher_core::auth::MemoryTokenVault;
use launcher_core::filesystem::AppPaths;
use launcher_core::mods::{ModSearchFilterSource, ModSearchQuery, ModSortBy, ModSource};
use launcher_core::settings::ModLoader;
use launcher_core::LauncherContext;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::env::temp_dir().join("aetheris-live-modpack-smoke");
    let _ = std::fs::remove_dir_all(&root);
    // Optional project id/slug argument (defaults to Fabulously Optimized on Modrinth).
    let project = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "1KVo5zza".to_string());
    let ctx = LauncherContext::initialize_with_vault(
        AppPaths::from_root(&root),
        Arc::new(MemoryTokenVault::default()),
    )
    .await?;

    // 1. Modpack search (Modrinth)
    let hits = ctx
        .search_mods(&ModSearchQuery {
            query: String::new(),
            mc_version: None,
            loader: None,
            sort: ModSortBy::Downloads,
            source: ModSearchFilterSource::Modrinth,
            project_type: "modpack".to_string(),
            offset: 0,
            limit: 5,
        })
        .await?;
    println!("search hits: {}", hits.len());
    for h in hits.iter().take(5) {
        println!("  {} | {} | {} | {}", h.source as u8, h.id, h.slug, h.title);
    }

    // 2. Version listing for a real modpack (Fabulously Optimized by default)
    let versions = ctx
        .list_mod_versions(
            ModSource::Modrinth,
            &project,
            Some("1.21.4"),
            Some(ModLoader::Fabric),
            None,
        )
        .await?;
    println!("versions for 1.21.4/fabric: {}", versions.len());
    for v in versions.iter().take(5) {
        println!(
            "  {} | {} | {:?} | loaders={:?} | url={}",
            v.version_number,
            v.filename,
            v.game_versions,
            v.loaders,
            v.download_url.is_some()
        );
    }

    let chosen = versions
        .iter()
        .find(|v| v.download_url.is_some())
        .ok_or("no downloadable version")?;
    println!(
        "installing: {} ({})",
        chosen.version_number, chosen.filename
    );

    // 3. Full download + install
    let (tx, mut rx) =
        tokio::sync::mpsc::unbounded_channel::<launcher_core::downloads::DownloadProgress>();
    let progress_task = tokio::spawn(async move {
        let mut last = 0usize;
        while let Some(p) = rx.recv().await {
            last += 1;
            if last.is_multiple_of(25) || (p.total_files > 0 && p.completed_files >= p.total_files)
            {
                println!(
                    "  progress[{}]: {}/{} files, {} bytes, {}",
                    p.operation,
                    p.completed_files,
                    p.total_files,
                    p.downloaded_bytes,
                    p.current_file
                );
            }
        }
    });

    let link = launcher_core::instances::ModpackLink {
        source: ModSource::Modrinth,
        project_id: project.clone(),
        version_id: Some(chosen.version_id.clone()),
        version_number: Some(chosen.version_number.clone()),
    };
    let res = ctx
        .install_modpack_url(
            chosen.download_url.as_deref().unwrap(),
            &chosen.filename,
            chosen.sha1.clone(),
            Some("FO Live Test".to_string()),
            Some(link),
            Some(tx),
        )
        .await;
    let _ = progress_task.await;

    match res {
        Ok(res) => {
            println!(
                "INSTALL OK: instance={} id={} files={} overrides={} loader={:?} {} mc={}",
                res.instance.name,
                res.instance.id,
                res.downloaded_files,
                res.extracted_overrides,
                res.instance.mod_loader,
                res.instance.loader_version.as_deref().unwrap_or("?"),
                res.instance.mc_version
            );
            let mods_dir = std::path::Path::new(&res.instance.game_dir).join("mods");
            let count = std::fs::read_dir(&mods_dir)?.count();
            println!("mods on disk: {count}");
            println!("instances: {}", ctx.list_instances().await?.len());

            // 4. Modpack update check (tracked project + installed version)
            let status = ctx.check_modpack_updates(&res.instance.id).await?;
            println!(
                "CHECK OK: linked={} project={:?} current={:?} found={} update_available={} latest={:?} versions={}",
                status.linked,
                status.project_title,
                status.current_version_number,
                status.current_version_found,
                status.update_available,
                status.latest_version_number,
                status.versions.len()
            );

            // 5. Optional in-place switch: `cargo run -p launcher-core --example live_modpack -- <project> switch`
            if std::env::args().nth(2).as_deref() == Some("switch") {
                let target = status.versions.iter().find(|v| {
                    v.version_id != chosen.version_id
                        && v.download_url.is_some()
                        && !v.external_download_required
                });
                if let Some(target) = target {
                    println!(
                        "switching to {} ({})",
                        target.version_number, target.version_id
                    );
                    let res2 = ctx
                        .switch_modpack_version(&res.instance.id, &target.version_id, None)
                        .await?;
                    println!(
                        "SWITCH OK: mc={} loader={:?} {} version={:?} files={} overrides={}",
                        res2.instance.mc_version,
                        res2.instance.mod_loader,
                        res2.instance.loader_version.as_deref().unwrap_or("?"),
                        res2.instance.modpack_version_number,
                        res2.downloaded_files,
                        res2.extracted_overrides
                    );
                    let status2 = ctx.check_modpack_updates(&res.instance.id).await?;
                    println!(
                        "AFTER SWITCH: current={:?} found={} update_available={} latest={:?}",
                        status2.current_version_number,
                        status2.current_version_found,
                        status2.update_available,
                        status2.latest_version_number
                    );
                    let res3 = ctx
                        .switch_modpack_version(&res.instance.id, &chosen.version_id, None)
                        .await?;
                    let status3 = ctx.check_modpack_updates(&res.instance.id).await?;
                    println!(
                        "SWITCH BACK OK: version={:?} update_available={}",
                        res3.instance.modpack_version_number, status3.update_available
                    );
                } else {
                    println!("no alternative downloadable version to switch to");
                }
            }
        }
        Err(err) => {
            println!("INSTALL FAILED: {err}");
            println!(
                "instances left behind: {}",
                ctx.list_instances().await?.len()
            );
            return Err(err.into());
        }
    }
    Ok(())
}
