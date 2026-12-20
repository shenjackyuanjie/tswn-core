//! 仅 GUI 启动时尝试更新技能榜；离线时仍由预设加载流程补齐缺失的内置榜单。

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use tempfile::NamedTempFile;
use tswn_openbox::backend::is_valid_skill_board;

const SCORE_URL: &str = "https://shenjack.top:10007/boards/api/score_now.toml";

pub fn check_on_startup() {
    let path = Path::new("setting/score_now.toml");
    if let Err(err) = update(path, download, || {
        MessageDialog::new()
            .set_title("技能榜更新")
            .set_description("检测到技能榜更新，是否使用最新技能榜?")
            .set_buttons(MessageButtons::YesNo)
            .show()
            == MessageDialogResult::Yes
    }) {
        MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("技能榜更新失败")
            .set_description(format!("无法更新 {}：{err}", path.display()))
            .show();
    }
}

fn download() -> Option<Vec<u8>> {
    let mut response = ureq::get(SCORE_URL)
        .config()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(3)))
        .build()
        .call()
        .ok()?;
    if response.status() != 200 {
        return None;
    }
    response.body_mut().with_config().limit(64 * 1024).read_to_vec().ok()
}

fn update(path: &Path, fetch: impl FnOnce() -> Option<Vec<u8>>, confirm: impl FnOnce() -> bool) -> io::Result<()> {
    let exists = path.try_exists()?;
    let Some(latest) = fetch().filter(|bytes| is_valid_skill_board(bytes)) else {
        return Ok(());
    };
    if exists && (fs::read(path)? == latest || !confirm()) {
        return Ok(());
    }

    // 写完再替换，避免写入失败截断旧榜；首次安装时也不能覆盖下载期间新建的文件。
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut file = NamedTempFile::new_in(dir)?;
    file.write_all(&latest)?;
    if exists {
        file.persist(path)?;
    } else if let Err(err) = file.persist_noclobber(path)
        && err.error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(err.error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tswn_openbox::presets::load_target_presets_from_root;

    const NEW: &[u8] = b"[sklfire]\npp = 9001\n";

    fn no_prompt() -> bool { panic!("此分支不应弹窗") }

    #[test]
    fn first_start_uses_download_before_preset_extraction() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("setting/score_now.toml");
        update(&path, || Some(NEW.to_vec()), no_prompt).unwrap();
        load_target_presets_from_root(root.path()).unwrap();
        assert_eq!(fs::read(&path).unwrap(), NEW);
        update(&path, || Some(NEW.to_vec()), no_prompt).unwrap();
    }

    #[test]
    fn failed_or_invalid_download_keeps_local_or_extracts_default() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("setting/score_now.toml");
        update(&path, || None, no_prompt).unwrap();
        load_target_presets_from_root(root.path()).unwrap();
        assert!(is_valid_skill_board(&fs::read(&path).unwrap()));

        fs::write(&path, b"custom").unwrap();
        for result in [
            None,
            Some(vec![]),
            Some(b"<html>error</html>".to_vec()),
            Some(b"[sklfire]".to_vec()),
        ] {
            update(&path, || result, no_prompt).unwrap();
            load_target_presets_from_root(root.path()).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"custom");
        }
    }

    #[test]
    fn even_line_ending_changes_require_consent() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("score_now.toml");
        let old = b"[sklfire]\r\npp = 9001\r\n";
        fs::write(&path, old).unwrap();
        update(&path, || Some(NEW.to_vec()), || false).unwrap();
        assert_eq!(fs::read(&path).unwrap(), old);
        update(&path, || Some(NEW.to_vec()), || true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), NEW);
    }

    #[test]
    fn preserves_file_created_during_download() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("score_now.toml");
        let fetch = || {
            fs::write(&path, b"custom").unwrap();
            Some(NEW.to_vec())
        };
        update(&path, fetch, no_prompt).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"custom");
    }

    #[test]
    #[ignore = "手动验证线上技能榜接口，需联网"]
    fn live_download_is_usable() {
        assert!(is_valid_skill_board(&download().expect("下载技能榜失败")));
    }
}
