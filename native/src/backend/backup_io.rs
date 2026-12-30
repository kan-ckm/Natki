// backup files picked, written and read

use super::*;

pub(super) async fn run_backup_export(ctx: &Ctx, scope: natki_core::backup::BackupScope) {
    let default_name = natki_core::backup::backup_default_filename();
    let Some(file) = crate::system::save_file("Export Natki backup", &default_name, "JSON", &["json"]).await else {
        ctx.send(Reply::BackupFinished { is_import: false, result: Ok(String::new()) });
        return;
    };
    let mod_list = if scope.modules {
        ctx.mods.read().await.clone()
    } else {
        Vec::new()
    };
    let result = match ctx.library.export_backup(scope, &mod_list).await {
        Ok(json) => natki_core::storage::write_atomic(&file, json.as_bytes(), natki_core::storage::WriteOptions::PLAIN)
            .map(|_| "Backup exported.".into())
            .map_err(|_| "Couldn't write the backup file.".into()),
        Err(e) => Err(format!("Couldn't export your backup ({e}).")),
    };
    ctx.send(Reply::BackupFinished { is_import: false, result });
}

pub(super) fn read_backup_preview(path: &str) -> Result<natki_core::backup::BackupPreview, String> {
    let raw = std::fs::read_to_string(path).map_err(|_| "Couldn't read that file.".to_string())?;
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "natki-backup.json".into());
    Library::preview_backup(&raw, file_name, path.to_string())
}

pub(super) async fn pick_backup_import(ctx: &Ctx) {
    let Some(file) = crate::system::pick_file("Import Natki backup", "JSON", &["json"]).await else { return };
    let path = file.to_string_lossy().into_owned();
    ctx.send(Reply::BackupImportReady(read_backup_preview(&path)));
}

pub(super) async fn run_backup_import(ctx: &Ctx, path: String, scope: natki_core::backup::BackupScope, mode: natki_core::backup::BackupMode) {
    let raw = match std::fs::read_to_string(&path) {
        Ok(r) => r,
        Err(_) => {
            ctx.send(Reply::BackupFinished { is_import: true, result: Err("Couldn't read that file.".into()) });
            return;
        }
    };
    let result = match ctx.library.import_backup(&raw, scope, mode).await {
        Ok((snap, _summary)) => {
            if scope.modules {
                let incoming = natki_core::backup::parse_backup_modules(&raw);
                if !incoming.is_empty() || matches!(mode, natki_core::backup::BackupMode::Replace) {
                    let updated = {
                        let mut guard = ctx.mods.write().await;
                        match mode {
                            natki_core::backup::BackupMode::Replace => {
                                *guard = incoming;
                            }
                            natki_core::backup::BackupMode::Merge => {
                                for m in incoming {
                                    if !guard.iter().any(|existing| existing.id == m.id) {
                                        guard.push(m);
                                    }
                                }
                            }
                        }
                        guard.clone()
                    };
                    let _ = modules::save(&ctx.library.data_dir(), &updated);
                    let _ = ctx.outgoing.send(Reply::Modules(updated));
                }
            }
            let _ = ctx.lib_outgoing.send(LibraryReply::Snapshot(snap));
            let _ = ctx.outgoing.send(Reply::Settings(ctx.library.get_settings().await));
            let _ = ctx.outgoing.send(Reply::AutoBackups(natki_core::backup::list_auto_backups(&ctx.library.data_dir())));
            let msg = match mode {
                natki_core::backup::BackupMode::Merge => "Backup merged. Safety snapshot saved.",
                natki_core::backup::BackupMode::Replace => "Backup restored. Safety snapshot saved.",
            };
            Ok(msg.into())
        }
        Err(e) => Err(format!("Couldn't import that backup ({e}).")),
    };
    ctx.send(Reply::BackupFinished { is_import: true, result });
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}
