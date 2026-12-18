//! `openrage verify`: archive data and game-specific formats.
//!
//! Every check has the same frame: the walker hands each wanted file to a
//! check of its kind on every core ([`for_each_entry_parallel`]), each worker
//! counts into its own stats, and the stats are merged, the errors sorted and
//! a summary printed.

use crate::*;

/// Stats one worker of a check keeps: counters, added up over the workers, and errors.
pub(crate) trait CheckStats: Default + Send {
    /// Adds the counters and errors of another worker.
    fn merge(&mut self, other: Self);
    /// The errors, taken out of the stats.
    fn take_errors(&mut self) -> Vec<String>;
}

/// A [`CheckStats`] whose counters all add up, with an `errors` field.
macro_rules! check_stats {
    ($(#[$meta:meta])* $name:ident { $($(#[$field_meta:meta])* $field:ident: $ty:ty),* $(,)? }) => {
        $(#[$meta])*
        #[derive(Default)]
        struct $name {
            $($(#[$field_meta])* $field: $ty,)*
            errors: Vec<String>,
        }

        impl $crate::cmd::verify::CheckStats for $name {
            fn merge(&mut self, other: Self) {
                $(self.$field += other.$field;)*
                self.errors.extend(other.errors);
            }

            fn take_errors(&mut self) -> Vec<String> {
                std::mem::take(&mut self.errors)
            }
        }
    };
}
pub(crate) use check_stats;

mod animations;
mod archives;
mod collision;
mod formats;
mod gta6;
mod meta;
mod model_writer;
mod parallel;
mod textures;

pub(crate) use animations::*;
pub(crate) use archives::*;
pub(crate) use collision::*;
pub(crate) use formats::*;
pub(crate) use gta6::*;
pub(crate) use meta::*;
pub(crate) use model_writer::*;
pub(crate) use parallel::*;
pub(crate) use textures::*;

/// The extensions of GTA V's models: drawables, fragments and drawable dictionaries.
const MODEL_EXTENSIONS: [&str; 3] = [".ydr", ".yft", ".ydd"];

/// Whether a file name ends with one of `extensions` (lower case, with the dot), in any case.
fn has_extension(name: &str, extensions: &[&str]) -> bool {
    let name = name.to_ascii_lowercase();
    extensions.iter().any(|x| name.ends_with(x))
}

/// Merges the stats of every worker; returns them and every error (those of
/// `more` too), sorted.
pub(crate) fn merge_checked<S: CheckStats>(all: Vec<S>, more: Vec<String>) -> (S, Vec<String>) {
    let mut total = S::default();
    for s in all {
        total.merge(s);
    }
    let mut errors = total.take_errors();
    errors.extend(more);
    errors.sort();
    (total, errors)
}

/// Runs `work` on every entry `wanted` accepts below the archive roots and
/// merges the stats: see [`merge_checked`].
fn check_entries<S: CheckStats>(
    starts: &[Start],
    wanted: impl Fn(&rage_rpf::Entry) -> bool + Sync,
    work: impl Fn(&Rpf7, EntryId, &str, &mut S) + Sync,
) -> (S, Vec<String>) {
    let (all, nested) = for_each_entry_parallel(starts, wanted, work);
    merge_checked(all, nested)
}

/// Reads a resource and parses it.
fn parse_resource<T, E>(
    a: &Rpf7,
    id: EntryId,
    parse: impl FnOnce(&rage_resource::Resource) -> Result<T, E>,
) -> Result<T>
where
    E: std::error::Error + Send + Sync + 'static,
{
    Ok(parse(&a.read_resource(id)?)?)
}

/// Prints the first `limit` errors, one `FAIL` line each.
pub(crate) fn print_failures(errors: &[String], limit: usize) {
    for e in errors.iter().take(limit) {
        outln!("FAIL {e}");
    }
}

/// Fails with the number of errors, if there are any.
pub(crate) fn fail_on_errors(errors: &[String]) -> Result<()> {
    if !errors.is_empty() {
        bail!("{} errors", errors.len());
    }
    Ok(())
}

/// The errors of a writer check, after its summary: the first 30, indented,
/// then fails with how many `what` failed.
fn list_failures(errors: &[String], what: &str) -> Result<()> {
    for e in errors.iter().take(30) {
        outln!("  {e}");
    }
    if errors.is_empty() { Ok(()) } else { bail!("{} {what} failed", errors.len()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    check_stats! {
        Counts {
            files: usize,
            seconds: f32,
        }
    }

    #[test]
    fn merged_stats_add_up_and_errors_come_sorted() {
        let a = Counts { files: 2, seconds: 1.5, errors: vec!["b.ydr: bad".into()] };
        let b = Counts { files: 1, seconds: 0.5, errors: vec!["a.ydr: bad".into()] };
        let (total, errors) = merge_checked(vec![a, b], vec!["0.rpf: does not open".into()]);
        assert_eq!((total.files, total.seconds), (3, 2.0));
        assert!(total.errors.is_empty());
        assert_eq!(errors, ["0.rpf: does not open", "a.ydr: bad", "b.ydr: bad"]);
    }

    #[test]
    fn extensions_match_in_any_case() {
        assert!(has_extension("Vehicles/ADDER.YFT", &MODEL_EXTENSIONS));
        assert!(has_extension("a.ydd", &MODEL_EXTENSIONS));
        assert!(!has_extension("a.ytd", &MODEL_EXTENSIONS));
        assert!(!has_extension("ydr", &[".ydr"]));
    }
}
