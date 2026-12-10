use std::io;
use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDate};
use rusqlite::Connection;

use crate::models::{app_setting, set_app_setting};
use crate::paths::AppPaths;
use crate::{Error, Result};

pub const KEEP: usize = 7;

const FOLDER_KEY: &str = "backup_folder";
const JOURNAL_ID_KEY: &str = "journal_id";

pub fn journal_id(conn: &Connection) -> Result<String> {
    if let Some(id) = app_setting(conn, JOURNAL_ID_KEY)?.filter(|id| is_plain_id(id)) {
        return Ok(id);
    }
    let id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
    set_app_setting(conn, JOURNAL_ID_KEY, Some(&id))?;
    Ok(id)
}

fn is_plain_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn latest(conn: &Connection, paths: &AppPaths) -> Result<Option<NaiveDate>> {
    let (dir, _) = folder(conn, paths)?;
    if !dir.is_dir() {
        return Ok(None);
    }
    let id = journal_id(conn)?;
    Ok(list(&dir, &id)?.first().and_then(|p| date_of(p, &id)))
}

pub fn folder(conn: &Connection, paths: &AppPaths) -> Result<(PathBuf, bool)> {
    Ok(match app_setting(conn, FOLDER_KEY)? {
        Some(chosen) => (PathBuf::from(chosen), true),
        None => (paths.backups_dir.clone(), false),
    })
}

pub fn set_folder(conn: &Connection, chosen: Option<&Path>) -> Result<()> {
    let value = match chosen {
        Some(dir) => {
            if !dir.is_absolute() || !dir.is_dir() {
                return Err(Error::Invalid(format!("{} isn't a folder", dir.display())));
            }
            Some(
                dir.to_str()
                    .ok_or_else(|| Error::Invalid("that folder's name can't be used".into()))?,
            )
        }
        None => None,
    };
    set_app_setting(conn, FOLDER_KEY, value)
}

pub fn daily(conn: &Connection, paths: &AppPaths, keep: usize) -> Result<Option<PathBuf>> {
    let (dir, _) = folder(conn, paths)?;
    let id = journal_id(conn)?;
    daily_in(conn, &dir, &id, keep, Local::now().date_naive())
}

fn daily_in(
    conn: &Connection,
    dir: &Path,
    id: &str,
    keep: usize,
    day: NaiveDate,
) -> Result<Option<PathBuf>> {
    daily_with(conn, dir, id, keep, day, make_private)
}

fn daily_with(
    conn: &Connection,
    dir: &Path,
    id: &str,
    keep: usize,
    day: NaiveDate,
    protect: impl Fn(&Path) -> io::Result<()>,
) -> Result<Option<PathBuf>> {
    if !dir.is_dir() {
        return Err(Error::Invalid(format!(
            "the backup folder {} isn't available",
            dir.display()
        )));
    }
    let target = dir.join(format!("bookshelf-{id}-{day}.sqlite3"));
    if target.exists() {
        return Ok(None);
    }
    let part = target.with_extension("sqlite3.part");
    let _ = std::fs::remove_file(&part);
    let part_str = part
        .to_str()
        .ok_or_else(|| Error::Invalid("backup path isn't valid UTF-8".into()))?;
    create_empty(&part)?;
    if let Err(e) = protect(&part) {
        log::warn!("couldn't make the backup private, the folder may not support it: {e}");
    }
    if let Err(e) = conn.execute("VACUUM INTO ?1", [part_str]) {
        let _ = std::fs::remove_file(&part);
        return Err(e.into());
    }
    std::fs::rename(&part, &target)?;
    prune(dir, id, keep);
    Ok(Some(target))
}

fn create_empty(path: &Path) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map(drop)
}

fn make_private(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
    }
    #[cfg(windows)]
    {
        crate::winacl::restrict_to_owner(path)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Ok(())
    }
}

fn prune(dir: &Path, id: &str, keep: usize) {
    let found = match list(dir, id) {
        Ok(found) => found,
        Err(e) => {
            log::warn!("couldn't look for old backups to remove: {e}");
            return;
        }
    };
    for old in found.into_iter().skip(keep) {
        if let Err(e) = std::fs::remove_file(&old) {
            let name = old.file_name().unwrap_or_default().to_string_lossy();
            log::warn!("couldn't remove the old backup {name}: {e}");
        }
    }
}

fn list(dir: &Path, id: &str) -> Result<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|p| date_of(p, id).is_some())
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    Ok(found)
}

fn date_of(path: &Path, id: &str) -> Option<NaiveDate> {
    let name = path.file_name()?.to_str()?;
    let day = name
        .strip_prefix("bookshelf-")?
        .strip_prefix(id)?
        .strip_prefix('-')?;
    let day = day.strip_suffix(".sqlite3")?;
    if day.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, models};

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 10, d).unwrap()
    }

    #[test]
    fn one_copy_a_day_and_old_ones_are_pruned() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();
        models::create_user(&conn, "Avery", None).unwrap();
        let backups = &paths.backups_dir;

        let id = journal_id(&conn).unwrap();
        assert_eq!(id, journal_id(&conn).unwrap(), "made once, then kept");
        let first = daily_in(&conn, backups, &id, 2, day(1))
            .unwrap()
            .expect("made a copy");
        assert!(
            daily_in(&conn, backups, &id, 2, day(1)).unwrap().is_none(),
            "once per day"
        );

        let copy = db::open(&first).unwrap();
        assert_eq!(models::list_users(&copy).unwrap().len(), 1);
        drop(copy);

        std::fs::write(backups.join("notes.txt"), "mine").unwrap();
        std::fs::write(
            backups.join("bookshelf-0000beef-2026-09-01.sqlite3"),
            "theirs",
        )
        .unwrap();
        daily_in(&conn, backups, &id, 2, day(2)).unwrap();
        daily_in(&conn, backups, &id, 2, day(3)).unwrap();
        let names: Vec<String> = list(backups, &id)
            .unwrap()
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            names,
            [
                format!("bookshelf-{id}-2026-10-03.sqlite3"),
                format!("bookshelf-{id}-2026-10-02.sqlite3")
            ]
        );
        assert!(backups.join("notes.txt").exists());
        assert!(backups
            .join("bookshelf-0000beef-2026-09-01.sqlite3")
            .exists());
        assert_eq!(latest(&conn, &paths).unwrap(), Some(day(3)));
    }

    #[test]
    fn a_damaged_journal_id_is_never_part_of_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();
        for bad in ["x/../../evil", r"..\..\evil", "", " ", "a b", "x.y"] {
            set_app_setting(&conn, JOURNAL_ID_KEY, Some(bad)).unwrap();
            let id = journal_id(&conn).unwrap();
            assert!(is_plain_id(&id), "{bad:?} gave {id:?}");
            assert_eq!(journal_id(&conn).unwrap(), id, "the new id is kept");
        }
        let made = daily(&conn, &paths, KEEP).unwrap().unwrap();
        assert_eq!(made.parent().unwrap(), paths.backups_dir);
        assert!(is_plain_id(&"a".repeat(64)));
        assert!(!is_plain_id(&"a".repeat(65)));
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn an_old_copy_that_wont_go_never_costs_the_new_one() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();
        models::create_user(&conn, "Avery", None).unwrap();
        let backups = &paths.backups_dir;
        let id = journal_id(&conn).unwrap();

        let stuck = backups.join(format!("bookshelf-{id}-2026-09-01.sqlite3"));
        std::fs::create_dir(&stuck).unwrap();
        std::fs::write(stuck.join("inside"), "x").unwrap();

        let made = daily_in(&conn, backups, &id, 1, day(1))
            .unwrap()
            .expect("today's copy is kept");
        assert_eq!(
            models::list_users(&db::open(&made).unwrap()).unwrap().len(),
            1
        );
        assert!(stuck.exists(), "tried, failed, and left for next time");
        daily_in(&conn, backups, &id, 1, day(2)).unwrap().unwrap();
        assert_eq!(
            names_in(backups),
            [
                format!("bookshelf-{id}-2026-09-01.sqlite3"),
                format!("bookshelf-{id}-2026-10-02.sqlite3"),
            ]
        );
    }

    #[test]
    fn a_backup_is_made_where_permissions_cant_be_set() {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(dir.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();
        models::create_user(&conn, "Avery", None).unwrap();
        let id = journal_id(&conn).unwrap();

        let unsupported = |_: &Path| Err(io::Error::from(io::ErrorKind::Unsupported));
        let made = daily_with(&conn, &paths.backups_dir, &id, KEEP, day(1), unsupported)
            .unwrap()
            .expect("made a copy");
        assert_eq!(
            models::list_users(&db::open(&made).unwrap()).unwrap().len(),
            1
        );
        assert_eq!(
            names_in(&paths.backups_dir),
            [format!("bookshelf-{id}-2026-10-01.sqlite3")],
            "no .part left behind"
        );
    }

    #[test]
    fn a_chosen_folder_is_used_and_never_invented() {
        let data = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let paths = AppPaths::in_dir(data.path()).unwrap();
        let conn = db::open(&paths.db_path).unwrap();

        assert_eq!(
            folder(&conn, &paths).unwrap(),
            (paths.backups_dir.clone(), false)
        );
        assert!(set_folder(&conn, Some(Path::new("relative/dir"))).is_err());
        set_folder(&conn, Some(elsewhere.path())).unwrap();
        assert_eq!(
            folder(&conn, &paths).unwrap(),
            (elsewhere.path().to_path_buf(), true)
        );

        let today = Local::now().date_naive();
        std::fs::write(
            elsewhere
                .path()
                .join(format!("bookshelf-0000beef-{today}.sqlite3")),
            "x",
        )
        .unwrap();
        let made = daily(&conn, &paths, KEEP)
            .unwrap()
            .expect("our own copy is still made");
        assert_eq!(made.parent().unwrap(), elsewhere.path());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&made).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        let gone = elsewhere.path().to_path_buf();
        drop(elsewhere);
        assert!(daily(&conn, &paths, KEEP).is_err());
        assert!(!gone.exists());

        set_folder(&conn, None).unwrap();
        assert!(!folder(&conn, &paths).unwrap().1);
    }
}
