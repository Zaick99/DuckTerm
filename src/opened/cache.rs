use super::*;
use std::fs::{self, File};

pub(super) static LEASES: Mutex<Vec<File>> = Mutex::new(vec![]);

pub(super) fn reserve(dir: &Path) -> Option<File> {
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let path = dir.join("lease");
    if path.is_symlink() {
        return None;
    }
    let file = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .ok()?;
    file.try_lock().ok()?;
    Some(file)
}

fn age(p: &Path) -> Option<Duration> {
    p.symlink_metadata().ok()?.modified().ok()?.elapsed().ok()
}

fn edit(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|s| s.to_string_lossy().starts_with("edit-"))
}

fn clip(dir: &Path) -> bool {
    dir.file_name()
        .is_some_and(|s| s.to_string_lossy().starts_with("clip-"))
}

// Registra il contenuto prima di consegnare i percorsi agli appunti. Mai seguire link.
fn tree(root: &Path) -> Option<(String, u64)> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut stack = vec![root.to_owned()];
    while let Some(path) = stack.pop() {
        let meta = path.symlink_metadata().ok()?;
        let name = path.strip_prefix(root).ok()?.as_os_str().as_encoded_bytes();
        hash.update((name.len() as u64).to_le_bytes());
        hash.update(name);
        if meta.is_dir() {
            hash.update([0]);
            let mut children = fs::read_dir(path)
                .ok()?
                .map(|e| e.map(|e| e.path()))
                .collect::<std::io::Result<Vec<_>>>()
                .ok()?;
            children.sort();
            stack.extend(children);
        } else if meta.is_file() {
            hash.update([1]);
            let stamp = disk_stamp(&path)?;
            total = total.checked_add(stamp.0)?;
            hash.update(stamp.2);
        } else {
            return None;
        }
    }
    let result: [u8; 32] = hash.finalize().into();
    Some((format!("{result:x?}"), total))
}

pub(super) fn seal_clip(dir: &Path) {
    if let Some((receipt, _)) = tree(&dir.join("data")) {
        let _ = fs::write(dir.join("sent"), receipt);
    }
}

fn eligible(dir: &Path) -> Option<(File, PathBuf, u64)> {
    let lease = reserve(dir)?;
    if (!edit(dir) && !clip(dir)) || dir.join("data").is_symlink() {
        return None;
    }
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        if !matches!(
            entry.file_name().to_str()?,
            "data" | "lease" | "origin" | "sent"
        ) || entry.path().is_symlink()
        {
            return None;
        }
    }
    if clip(dir) {
        let data = dir.join("data");
        let (receipt, size) = tree(&data)?;
        return (fs::read_to_string(dir.join("sent")).ok()? == receipt)
            .then_some((lease, data, size));
    }
    if pending(dir) {
        return None;
    }
    let file = fs::read_dir(dir.join("data")).ok()?.next()?.ok()?.path();
    let size = file.metadata().ok()?.len();
    Some((lease, file, size))
}

pub(super) fn clean(dir: &Path) -> bool {
    let Some((_lease, file, _)) = eligible(dir) else {
        return false;
    };
    if clip(dir) {
        if fs::remove_dir_all(file).is_err() {
            return false;
        }
    } else if pending(dir)
        || fs::remove_file(file).is_err()
        || fs::remove_dir(dir.join("data")).is_err()
    {
        return false;
    }
    for name in ["sent", "origin", "lease"] {
        let _ = fs::remove_file(dir.join(name));
    }
    fs::remove_dir(dir).is_ok()
}

pub(super) fn sweep_one(dir: &Path) -> Option<PathBuf> {
    if !dir.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let week = Duration::from_secs(7 * 86400);
    if edit(dir) {
        if pending(dir) {
            return Some(dir.join("data"));
        }
        if age(dir).is_some_and(|a| a >= week) && age(&dir.join("sent")).is_some_and(|a| a >= week)
        {
            clean(dir);
        }
    } else if clip(dir) && age(dir)? >= week {
        clean(dir);
    }
    None
}

fn inventory() -> (String, Vec<PathBuf>) {
    let mut list = Vec::new();
    let mut text = String::new();
    let mut total = 0;
    for entry in fs::read_dir(room()).into_iter().flatten().flatten() {
        let dir = entry.path();
        if !edit(&dir) && !clip(&dir) {
            continue;
        }
        let Some((_lease, file, size)) = eligible(&dir) else {
            continue;
        };
        let origin =
            fs::read_to_string(dir.join("origin")).unwrap_or_else(|_| file.display().to_string());
        let age = age(&dir.join("sent")).unwrap_or_default().as_secs() / 3600;
        total += size;
        list.push(dir);
        text.push_str(&format!(
            "\n{} · {} B · {} h · {:?}",
            list.len(),
            size,
            168u64.saturating_sub(age),
            origin
        ));
    }
    (
        format!(
            "{}: {} · {} B{text}",
            tr("Copie sincronizzate · scadenza"),
            list.len(),
            total
        ),
        list,
    )
}

pub(super) async fn panel(s: &Shared, mut text: String, edit: bool) -> bool {
    if edit {
        text.push('\n');
        text.push_str(tr(
            "SFTP non garantisce la scrittura condizionale. Verifichiamo permessi e proprietario; data, ACL e altri metadati possono cambiare.",
        ));
    }
    let (summary, list) = tokio::task::spawn_blocking(inventory)
        .await
        .unwrap_or_default();
    let mut fields = vec![];
    if !list.is_empty() {
        text.push('\n');
        text.push_str(&summary);
        fields.push((tr("Elimina copia n. (facoltativo)").into(), true));
    }
    let Some(answer) = s.ask(tr("Apri"), text, fields, tr("Apri"), false).await else {
        return false;
    };
    if let Some(dir) = answer
        .first()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| list.get(i))
    {
        let dir = dir.clone();
        if s.ask(
            tr("Elimina"),
            dir.display().to_string(),
            vec![],
            tr("Elimina"),
            true,
        )
        .await
        .is_some()
            && !tokio::task::spawn_blocking(move || clean(&dir))
                .await
                .unwrap_or(false)
        {
            say(
                Some(s),
                tr("Elimina").into(),
                tr("Esito non verificato").into(),
            );
        }
    }
    true
}
