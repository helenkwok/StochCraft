//! A live run (one replication stepped for watching) is the same replication as a plain run:
//! advanced in uneven slices, or one event at a time, it ends with exactly the report
//! `Compiled::run` gives with the same random stream, and its state can be read on the way.
#![allow(clippy::panic)]

use stochcraft_blocks::{Builder, Compiled, compile};
use stochcraft_model::{Dist, ElementId, Experiment, Model, Need};
use stochcraft_random::Rng;

fn model() -> Model {
    let mut b = Builder::new();
    b.pool("staff", 2, &[]);
    let src = b.source("arrivals", Dist::exponential_rate(1.5), None);
    let desk = b.server("desk", 2, Dist::exponential_rate(1.0));
    let walk = b.delay("walk", Dist::Uniform { min: 0.5, max: 1.5 });
    let help = b.shared_task(
        "help",
        Dist::exponential_rate(1.2),
        vec![Need::Resource {
            id: ElementId::unchecked("staff"),
            quantity: 1,
        }],
        0.0,
    );
    let out = b.sink("exit");
    b.connect(src, desk);
    b.connect(desk, walk);
    b.connect(walk, help);
    b.connect(help, out);
    b.build(Experiment {
        warmup: 20.0,
        duration: 200.0,
        replications: 1,
        ..Experiment::default()
    })
}

fn compiled() -> Compiled {
    let c = compile(&model());
    let Ok(c) = c else { panic!("{c:?}") };
    c
}

#[test]
fn a_live_run_in_slices_matches_a_plain_run() {
    let c = compiled();
    let plain = c.run(Rng::new(7));
    let mut live = c.live(Rng::new(7));
    assert_eq!(live.now(), 0.0);
    assert_eq!(live.end(), 220.0);
    let mut t = 0.0;
    let mut most_waiting = 0.0f64;
    while !live.is_done() {
        t += 3.7;
        let r = live.advance_to(t);
        assert!(r.is_ok(), "{r:?}");
        assert!(live.now() <= live.end());
        let states = live.states();
        // Four elements and one pool, each balanced: what entered left, was lost, or is inside.
        assert_eq!(states.len(), 6);
        for s in &states[..5] {
            assert!(s.busy >= 0.0 && s.waiting >= 0.0, "{s:?}");
        }
        most_waiting = most_waiting.max(states[1].waiting);
        assert!(states[5].busy <= 2.0, "{:?}", states[5]);
    }
    assert!(most_waiting > 0.0, "someone waited at the desk");
    assert_eq!(Ok(live.report()), plain);
}

#[test]
fn stepping_one_event_at_a_time_matches_too() {
    let c = compiled();
    let plain = c.run(Rng::new(11));
    let mut live = c.live(Rng::new(11));
    let mut steps = 0u64;
    let mut last = 0.0;
    loop {
        match live.step() {
            Ok(Some(t)) => {
                assert!(t >= last, "time never goes back");
                last = t;
                steps += 1;
            }
            Ok(None) => break,
            Err(e) => panic!("{e:?}"),
        }
    }
    assert!(steps > 100, "{steps}");
    assert!(live.is_done());
    assert_eq!(Ok(live.report()), plain);
    // Past the end, nothing more happens.
    assert_eq!(live.step(), Ok(None));
    assert_eq!(live.now(), live.end());
}

#[test]
fn the_report_so_far_covers_the_time_run() {
    let c = compiled();
    let mut live = c.live(Rng::new(3));
    assert!(live.advance_to(120.0).is_ok());
    let r = live.report();
    assert_eq!(r.warmup, 20.0);
    assert_eq!(r.duration, 100.0);
    let desk = r.element("desk").and_then(|e| e.utilisation);
    assert!(desk.is_some_and(|u| (0.0..=1.0).contains(&u)), "{desk:?}");
}

/// A replication run a bounded number of events at a time (how the browser runs without
/// workers, #43) ends with exactly the plain run's report, whatever the slice size, with or
/// without a stop condition. Slices of one event put the warm-up's end on a slice boundary.
#[test]
fn advancing_by_events_matches_a_plain_run() {
    let mut stopping = model();
    stopping.experiment.stop = Some(stochcraft_model::Stop::Count {
        element: ElementId::unchecked("exit"),
        count: 40,
    });
    let stopping = compile(&stopping).unwrap_or_else(|e| panic!("{e:?}"));
    for (c, stops) in [(compiled(), false), (stopping, true)] {
        let plain = c.run(Rng::new(5));
        assert_eq!(
            plain.as_ref().map(|r| r.stopped_at.is_some()),
            Ok(stops),
            "the stop is met"
        );
        for budget in [1, 2, 7, 500, u64::MAX] {
            let mut live = c.live(Rng::new(5));
            let mut slices = 0u64;
            loop {
                let before = live.events();
                let done = live.advance_by(budget).unwrap_or_else(|e| panic!("{e:?}"));
                assert!(live.events() - before <= budget, "at most {budget} events");
                slices += 1;
                if done {
                    break;
                }
            }
            assert!(live.is_done());
            assert_eq!(Ok(live.report()), plain, "slices of {budget}");
            if budget == 1 {
                assert!(slices > 100, "{slices}");
            }
        }
    }
}

/// Advancing towards a time a bounded number of events at a time (how watching a run spreads a
/// jump or a step over frames, #76) stops at that time, never past it, and from slice to slice
/// runs the events of `advance_to`: the state on arriving, and the report at the end, match.
#[test]
fn advancing_towards_a_time_by_events_matches_advance_to() {
    let c = compiled();
    for budget in [1, 3, 50] {
        let mut whole = c.live(Rng::new(9));
        let mut sliced = c.live(Rng::new(9));
        for target in [0.0, 13.5, 13.5, 20.0, 97.25, 1e9] {
            assert!(whole.advance_to(target).is_ok());
            loop {
                let before = sliced.events();
                let got = sliced
                    .advance_toward(target, budget)
                    .unwrap_or_else(|e| panic!("{e:?}"));
                assert!(sliced.events() - before <= budget);
                assert!(sliced.now() <= target.min(sliced.end()));
                if got {
                    break;
                }
            }
            assert_eq!(sliced.now(), whole.now(), "slices of {budget} to {target}");
            assert_eq!(sliced.events(), whole.events());
            assert_eq!(sliced.states(), whole.states());
        }
        assert!(sliced.is_done());
        assert_eq!(sliced.report(), whole.report());
    }
}

/// `next_event_time` is where `step` goes, and is `None` once nothing more happens before the
/// end.
#[test]
fn the_next_event_time_is_where_a_step_goes() {
    let c = compiled();
    let mut live = c.live(Rng::new(4));
    for _ in 0..50 {
        let next = live.next_event_time();
        assert_eq!(live.step(), Ok(next));
    }
    assert!(live.advance_to(live.end()).is_ok());
    assert_eq!(live.next_event_time(), None);
}

/// An arrival turned away by a full buffer is counted as lost twice, by its source and by the
/// buffer, but it left the model once: `gone` counts it once, where it left. What came in is
/// then what went out, is gone, or is still inside.
#[test]
fn an_arrival_turned_away_is_gone_once() {
    let mut b = Builder::new();
    let arrivals = b.source("arrivals", Dist::exponential_rate(2.0), None);
    let desk = b.buffered_server("desk", 1, Dist::exponential_rate(1.0), 1);
    let exit = b.sink("exit");
    b.connect(arrivals, desk);
    b.connect(desk, exit);
    let c = compile(&b.build(Experiment {
        warmup: 0.0,
        duration: 500.0,
        replications: 1,
        ..Experiment::default()
    }));
    let Ok(c) = c else { panic!("{c:?}") };
    let mut live = c.live(Rng::new(3));
    let r = live.advance_to(250.0);
    assert!(r.is_ok(), "{r:?}");
    let states = live.states();
    let at = |id: &str| {
        states
            .iter()
            .find(|s| s.id.as_str() == id)
            .unwrap_or_else(|| panic!("{id}"))
    };
    let (source, desk, exit) = (at("arrivals"), at("desk"), at("exit"));
    // Some were turned away, counted at both, and gone once, at the desk.
    assert!(source.lost > 0);
    assert_eq!(desk.lost, source.lost);
    assert_eq!(desk.gone, source.lost);
    assert_eq!(source.gone, 0);
    let created = (source.entered) as f64;
    let accounted = exit.left as f64 + desk.gone as f64 + desk.inside;
    assert_eq!(created, accounted, "{states:?}");
}
