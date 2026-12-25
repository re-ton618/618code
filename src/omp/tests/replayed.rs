//! A whole session as OMP 19.8 had it, played to the app, which is then started
//! again ([`crate::testing::replay`]).

use crate::agent::Agent;
use crate::testing::replay::replay;

#[test]
fn what_steers_a_turn_stands_where_omp_took_it_after_a_restart_too() {
    let session = replay(Agent::Omp, include_str!("steered.jsonl"));
    session.is_kept();
    for (row, there) in [
        ("user The word pear", true),
        ("fig", false),
        ("user /skill:tiny and kiwi", true),
        ("user Say date.", true),
        ("lemon", false),
        ("melon", false),
    ] {
        assert_eq!(session.has(row), there, "{row}: {:#?}", session.live);
    }
    assert_eq!(session.typed, "Say melon.\n\nSay lemon.");
}
