//! The last look before a batch begins. The system's question about Photos may stay on the screen for minutes, and
//! the window can be used meanwhile, so what the user agreed to may no longer be what would happen.

/// What the user agreed to.
#[derive(Clone, Copy)]
pub struct Asked {
    /// They saw how many originals would go to the trash, and said yes.
    pub moves: bool,
    /// The state of the choices that they were looking at.
    pub round: u64,
}

/// How things are.
#[derive(Clone, Copy)]
pub struct Now {
    pub round: u64,
    /// Originals would go to the trash.
    pub trash: bool,
}

fn check(asked: Asked, now: Now) -> Result<(), &'static str> {
    if asked.round != now.round {
        return Err("changed");
    }
    if now.trash && !asked.moves {
        return Err("confirm");
    }
    Ok(())
}

/// `look` tells how things are and keeps them that way for as long as its first value lives. `wait` may take long,
/// and nothing is held while it does. Afterwards everything is looked at again: only what comes back here may be
/// used to begin.
pub fn pass<G>(
    asked: Asked,
    look: impl Fn() -> (G, Now),
    wait: impl FnOnce() -> Result<(), &'static str>,
) -> Result<G, &'static str> {
    check(asked, look().1)?;
    wait()?;
    let (held, now) = look();
    check(asked, now)?;
    Ok(held)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn state(trash: bool) -> Mutex<Now> {
        Mutex::new(Now { round: 7, trash })
    }
    fn run(s: &Mutex<Now>, moves: bool, during: impl FnOnce(&mut Now)) -> Result<(), &'static str> {
        let look = || {
            let g = s.lock().unwrap();
            let now = *g;
            (g, now)
        };
        // the lock is free while the system asks, or this would hang
        pass(Asked { moves, round: 7 }, look, || {
            during(&mut s.lock().unwrap());
            Ok(())
        })
        .map(drop)
    }

    #[test]
    fn nothing_moves_without_a_yes() {
        let asked = |_: &mut Now| panic!("must not even ask about Photos");
        assert_eq!(run(&state(true), false, asked), Err("confirm"));
        assert_eq!(run(&state(true), true, |_| {}), Ok(()));
        assert_eq!(run(&state(false), false, |_| {}), Ok(()));
    }

    #[test]
    fn changed_while_the_system_was_asking() {
        // to the trash after all: nobody has agreed to that
        let s = state(false);
        let r = run(&s, false, |n| (n.trash, n.round) = (true, 8));
        assert_eq!(r, Err("changed"));
        // another batch, with other numbers than those that were shown
        assert_eq!(run(&state(true), true, |n| n.round = 8), Err("changed"));
        // even if it was forgotten to count the change
        assert_eq!(run(&s, false, |n| n.round = 7), Err("changed"));
        let r = run(&state(false), false, |n| n.trash = true);
        assert_eq!(r, Err("confirm"));
    }

    #[test]
    fn an_old_window_starts_nothing() {
        let s = state(true);
        s.lock().unwrap().round = 9;
        let asked = |_: &mut Now| panic!("must not even ask about Photos");
        assert_eq!(run(&s, true, asked), Err("changed"));
    }

    #[test]
    fn photos_says_no() {
        let look = || {
            (
                (),
                Now {
                    round: 1,
                    trash: false,
                },
            )
        };
        let asked = Asked {
            moves: false,
            round: 1,
        };
        assert_eq!(pass(asked, look, || Err("photos")), Err("photos"));
    }
}
