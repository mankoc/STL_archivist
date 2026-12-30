//! The print queue (`to_print`), the prints made (`printed_count`, `last_printed`) and the
//! rating (1 to 5) of models: how a library is used rather than what its archives hold, so
//! no sidecar carries them (backups and sync do, with the database) and setting them does
//! not change `updated_at`.

use rusqlite::{OptionalExtension, Transaction, params};

use super::Result;

/// A change to the print queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    Add,
    Remove,
    /// Add them all, unless all are in the queue already: then remove them.
    Toggle,
}

/// What to change; `None` leaves a part alone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Change {
    pub queue: Option<Queue>,
    /// A print made on this day (`YYYY-MM-DD`): one more print, the last print's day, and
    /// out of the queue (after `queue`).
    pub printed_on: Option<String>,
    /// `Some(None)` clears the rating.
    pub rating: Option<Option<i64>>,
}

/// What a change to the print queue or the prints did.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// The models that changed.
    pub changed: Vec<i64>,
    /// What the queue change made of them (a toggle's answer).
    pub to_print: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
struct Marks {
    to_print: bool,
    printed_count: i64,
    last_printed: Option<String>,
    rating: Option<i64>,
}

/// Apply `change` to the models `ids` (ids of no model are passed over).
pub fn apply(tx: &Transaction, ids: &[i64], change: &Change) -> Result<Outcome> {
    let to_print = match change.queue {
        None => None,
        Some(Queue::Add) => Some(true),
        Some(Queue::Remove) => Some(false),
        Some(Queue::Toggle) => {
            let outside: i64 = tx.query_row(
                "SELECT count(*) FROM models WHERE id IN (SELECT value FROM json_each(?1)) AND NOT to_print",
                [super::id_json(ids)],
                |r| r.get(0),
            )?;
            Some(outside > 0)
        }
    };
    let mut read = tx.prepare("SELECT to_print, printed_count, last_printed, rating FROM models WHERE id = ?1")?;
    let mut write = tx.prepare("UPDATE models SET to_print = ?2, printed_count = ?3, last_printed = ?4, rating = ?5 WHERE id = ?1")?;
    let mut changed = Vec::new();
    for &id in ids {
        let Some(old) = read
            .query_row([id], |r| {
                Ok(Marks {
                    to_print: r.get::<_, Option<bool>>(0)?.unwrap_or(false),
                    printed_count: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                    last_printed: r.get(2)?,
                    rating: r.get(3)?,
                })
            })
            .optional()?
        else {
            continue;
        };
        let mut new = old.clone();
        if let Some(q) = to_print {
            new.to_print = q;
        }
        if let Some(day) = &change.printed_on {
            new.printed_count += 1;
            new.last_printed = Some(day.clone());
            new.to_print = false;
        }
        if let Some(r) = change.rating {
            new.rating = r;
        }
        if new != old {
            write.execute(params![id, new.to_print, new.printed_count, new.last_printed, new.rating])?;
            changed.push(id);
        }
    }
    Ok(Outcome { changed, to_print })
}

/// Whether `day` is a `YYYY-MM-DD` date.
pub fn is_day(day: &str) -> bool {
    let b = day.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
        && matches!(day[5..7].parse::<u8>(), Ok(1..=12))
        && matches!(day[8..10].parse::<u8>(), Ok(1..=31))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{Vectors, migrate, open};

    fn marks(tx: &Transaction, id: i64) -> (bool, i64, Option<String>, Option<i64>) {
        tx.query_row("SELECT to_print, printed_count, last_printed, rating FROM models WHERE id = ?1", [id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })
        .unwrap()
    }

    #[test]
    fn queue_prints_and_ratings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lib.db");
        migrate(&path, &Vectors::default()).unwrap();
        let mut conn = open(&path).unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(
            "INSERT INTO libraries (id, uuid, root, name) VALUES (1, 'u1', 'D:/STL', 'STL');
             INSERT INTO models (id, title, library_id, rel_path, archive_hash, is_missing, to_print) VALUES
               (1, 'A', 1, 'a.zip', 'h1', 0, 1), (2, 'B', 1, 'b.zip', 'h2', 0, 0);",
        )
        .unwrap();
        // A toggle adds them all while one is outside the queue, then removes them.
        let out = apply(&tx, &[1, 2, 99], &Change { queue: Some(Queue::Toggle), ..Change::default() }).unwrap();
        assert_eq!((out.changed, out.to_print), (vec![2], Some(true)));
        let out = apply(&tx, &[1, 2], &Change { queue: Some(Queue::Toggle), ..Change::default() }).unwrap();
        assert_eq!((out.changed, out.to_print), (vec![1, 2], Some(false)));
        // A print counts, dates and leaves the queue.
        apply(&tx, &[1], &Change { queue: Some(Queue::Add), ..Change::default() }).unwrap();
        let printed = Change { printed_on: Some("2026-12-24".into()), ..Change::default() };
        apply(&tx, &[1], &printed).unwrap();
        apply(&tx, &[1], &Change { printed_on: Some("2026-12-26".into()), rating: Some(Some(4)), ..Change::default() }).unwrap();
        assert_eq!(marks(&tx, 1), (false, 2, Some("2026-12-26".into()), Some(4)));
        // Nothing to change: nothing changed.
        assert!(apply(&tx, &[1], &Change { rating: Some(Some(4)), ..Change::default() }).unwrap().changed.is_empty());
        apply(&tx, &[1], &Change { rating: Some(None), ..Change::default() }).unwrap();
        assert_eq!(marks(&tx, 1).3, None);
    }

    #[test]
    fn days() {
        assert!(is_day("2026-12-26"));
        for bad in ["2026-13-01", "2026-1-01", "26-12-2026", "2026-12-26T00", "2026/12/26", ""] {
            assert!(!is_day(bad), "{bad}");
        }
    }
}
