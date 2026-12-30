// settings, modules, profiles and updates

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn get_settings(self) -> Option<Reply> {
        let Ctx { library, .. } = self;
        Some(Reply::Settings(library.get_settings().await))
    }

    pub(in crate::backend) async fn modules(self) -> Option<Reply> {
        let mods = self.mods.read().await.clone();
        Some(Reply::Modules(mods))
    }

    pub(in crate::backend) async fn module_add(self, link: String) -> Option<Reply> {
        let Ctx { innertube, library, mods, outgoing, .. } = self;
        match modules::fetch(&innertube.http, &library.data_dir(), &link).await {
            Ok(module) => {
                let mut list = mods.write().await;
                let name = module.name.clone();
                for old in list.iter().filter(|m| m.id == module.id && m.dir != module.dir) {
                    modules::remove_files(old);
                }
                list.retain(|m| m.id != module.id);
                list.push(module);
                let _ = modules::save(&library.data_dir(), &list);
                let _ = outgoing.send(Reply::Toast(format!("Added {name}.")));
                Some(Reply::Modules(list.clone()))
            }
            Err(message) => Some(Reply::Toast(message)),
        }
    }

    pub(in crate::backend) async fn module_pick_file(self) -> Option<Reply> {
        let Ctx { library, mods, outgoing, .. } = self;
        let picked = crate::system::pick_file("Import a module", "Module archives", &["zip", "natki", "mochy", "json"]).await;
        if let Some(path) = picked {
            let data_dir = library.data_dir();
            let res = tokio::task::spawn_blocking(move || modules::install_file(&data_dir, &path))
                .await
                .unwrap_or_else(|_| Err("Couldn't read that module.".into()));
            match res {
                Ok(module) => {
                    let mut list = mods.write().await;
                    let name = module.name.clone();
                    for old in list.iter().filter(|m| m.id == module.id && m.dir != module.dir) {
                        modules::remove_files(old);
                    }
                    list.retain(|m| m.id != module.id);
                    list.push(module);
                    let _ = modules::save(&library.data_dir(), &list);
                    let _ = outgoing.send(Reply::Toast(format!("Added {name}.")));
                    Some(Reply::Modules(list.clone()))
                }
                Err(message) => Some(Reply::Toast(message)),
            }
        } else {
            Some(Reply::Modules(mods.read().await.clone()))
        }
    }

    pub(in crate::backend) async fn module_save(self, module: Module) -> Option<Reply> {
        let Ctx { library, mods, .. } = self;
        let mut list = mods.write().await;
        if let Some(slot) = list.iter_mut().find(|m| m.id == module.id) {
            *slot = module;
        }
        let _ = modules::save(&library.data_dir(), &list);
        Some(Reply::Modules(list.clone()))
    }

    pub(in crate::backend) async fn module_remove(self, id: String) -> Option<Reply> {
        let Ctx { library, mods, .. } = self;
        let mut list = mods.write().await;
        for removed in list.iter().filter(|m| m.id == id) {
            modules::remove_files(removed);
        }
        list.retain(|m| m.id != id);
        let _ = modules::save(&library.data_dir(), &list);
        Some(Reply::Modules(list.clone()))
    }

    pub(in crate::backend) async fn profile(self, edit: ProfileEdit) -> Option<Reply> {
        let news = tokio::task::spawn_blocking(move || match edit {
            ProfileEdit::Create(name) => profiles::create(&name).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
            ProfileEdit::Rename { id, name } => profiles::rename(&id, &name).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
            ProfileEdit::Delete(id) => profiles::delete(&id).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
            ProfileEdit::Passcode { id, code } => profiles::set_passcode(&id, code.as_deref()).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
            ProfileEdit::Check { id, code } => ProfileNews::Checked { result: profiles::check(&id, &code), id },
        })
        .await
        .unwrap_or_else(|_| ProfileNews::Failed("Something went wrong with the profiles. Try again.".into()));
        Some(Reply::Profiles(news))
    }

    pub(in crate::backend) async fn check_update(self, previews: bool, manual: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let news = match updater::check(&innertube.http, env!("CARGO_PKG_VERSION"), previews).await {
            Ok(Some(release)) => UpdateNews::Available(release),
            Ok(None) => UpdateNews::UpToDate { manual },
            Err(message) => UpdateNews::CheckFailed { message, manual },
        };
        Some(Reply::Update(news))
    }

    pub(in crate::backend) async fn download_update(self, release: Release) -> Option<Reply> {
        let Ctx { innertube, outgoing, wake, .. } = self;
        // progress goes out every couple of percent so the settings card moves without flooding the ui
        let last = std::sync::atomic::AtomicU32::new(0);
        let (tx, wk) = (outgoing.clone(), wake.clone());
        let result = updater::download(&innertube.http, &release, |p| {
            let step = (p * 50.0) as u32;
            if last.swap(step, std::sync::atomic::Ordering::Relaxed) != step && tx.send(Reply::Update(UpdateNews::Progress(p))).is_ok() {
                wk();
            }
        })
        .await;
        Some(Reply::Update(match result {
            Ok(prepared) => UpdateNews::Ready(prepared),
            Err(message) => UpdateNews::Failed(message),
        }))
    }

    pub(in crate::backend) async fn mcp_restart(self) -> Option<Reply> {
        let Ctx { library, mcp_host, .. } = self;
        let current = library.get_settings().await;
        mcp_host.lock().await.stop();
        mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&current)).await;
        None
    }
}
