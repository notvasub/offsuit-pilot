//! Plays random hands in a small simulator that shows only what Offsuit shows, sometimes missing readings, and
//! compares the rebuilt betting history with the real one.

use offsuit_pilot::tracker::{Blinds, Hand, Lost, ME, Move, Reading, Seats, deal};

const LOW: Blinds = Blinds { small: 1, big: 2 };

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ self.0 >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ z >> 31
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self) -> f64 {
        self.next() as f64 / u64::MAX as f64
    }
}

struct Game {
    blinds: Blinds,
    stack: [i64; 6],
    put: [i64; 6],
    live: Vec<usize>,
    pot: i64,
    labels: [u8; 6],
    hist: Vec<(usize, Move)>,
    hand: Hand,
}

impl Game {
    fn reading(&self, mine: bool) -> Reading {
        Reading {
            bets: std::array::from_fn(|s| self.put[s]),
            stacks: std::array::from_fn(|s| self.stack[s]),
            folded: (0..5).filter(|s| self.labels[*s] > 0).collect(),
            pot: self.pot,
            mine,
        }
    }

    fn show(&mut self, mine: bool) -> Result<(), Lost> {
        self.hand.see(&self.reading(mine))
    }
}

/// Returns how many turns I had.
fn game(rng: &mut Rng, missed: f64, blinds: Blinds) -> Result<u32, Lost> {
    let small = rng.below(6);
    let order: Vec<usize> = (0..6).map(|k| (small + k) % 6).collect();
    let mut stack: [i64; 6] = std::array::from_fn(|_| [30, 60, 150, 200, 500][rng.below(5)] * blinds.small);
    let start = stack;
    let mut put = [0; 6];
    for (seat, blind) in [(order[0], blinds.small), (order[1], blinds.big)] {
        put[seat] = blind;
        stack[seat] -= blind;
    }
    let bets: [i64; 5] = std::array::from_fn(|s| put[s]);
    let hand = Hand::new(blinds, &bets, Seats::all())?;
    let live = (0..6).collect();
    let mut g = Game { blinds, stack, put, live, pot: 0, labels: [0; 6], hist: vec![], hand };
    let (mut cur, mut turns) = (blinds.big, 0);
    for street in 0..4 {
        let first: Vec<usize> =
            if street == 0 { order[2..].iter().chain(&order[..2]).copied().collect() } else { order.clone() };
        let mut queue: Vec<usize> = first.into_iter().filter(|s| g.live.contains(s) && g.stack[*s] > 0).collect();
        if g.live.iter().filter(|s| g.stack[**s] > 0).count() < 2 {
            queue.clear();
        }
        while !queue.is_empty() && g.live.len() > 1 {
            let s = queue.remove(0);
            let owe = cur - g.put[s];
            let others = g.live.iter().any(|x| *x != s && g.stack[*x] > 0);
            if owe <= 0 && !others {
                continue;
            }
            if s == ME {
                g.show(true)?;
                turns += 1;
                assert_eq!((g.hand.turn(), &g.hand.hist, g.hand.price()), (Some(ME), &g.hist, owe));
                assert_eq!(g.hand.starts(&g.stack), start);
            }
            let x = rng.chance();
            if g.stack[s] > owe && others && x < 0.2 {
                let more = (cur + owe.max(g.blinds.big)).max(cur + (2 + rng.below(38)) as i64 * g.blinds.small);
                let to = more.min(g.put[s] + g.stack[s]);
                g.stack[s] -= to - g.put[s];
                g.put[s] = to;
                cur = to;
                let k = order.iter().position(|o| *o == s).unwrap();
                let next = order[k + 1..].iter().chain(&order[..k]).copied();
                queue = next.filter(|o| g.live.contains(o) && g.stack[*o] > 0).collect();
                g.hist.push((s, Move::Raise(to)));
            } else if owe <= 0 {
                g.hist.push((s, Move::Check));
            } else if x < 0.6 {
                let pay = owe.min(g.stack[s]);
                g.stack[s] -= pay;
                g.put[s] += pay;
                g.hist.push((s, Move::Call));
            } else {
                g.live.retain(|l| *l != s);
                g.hist.push((s, Move::Fold));
                g.labels[s] = 4;
            }
            if s == ME {
                let what = g.hist.last().unwrap().1;
                g.hand.apply(ME, what, (what == Move::Call).then_some(g.put[s]))?;
                if g.stack[s] == 0 {
                    g.hand.allin.add(ME);
                    g.hand.advance();
                }
            }
            if !g.live.contains(&ME) {
                return Ok(turns);
            }
            g.labels = g.labels.map(|n| n.saturating_sub(1));
            if rng.chance() > missed {
                g.show(false)?;
            }
        }
        if g.live.len() < 2 {
            return Ok(turns);
        }
        if rng.chance() < 0.5 {
            g.show(false)?;
        }
        g.pot += g.put.iter().sum::<i64>();
        g.put = [0; 6];
        cur = 0;
        g.show(false)?;
    }
    Ok(turns)
}

#[test]
fn the_history_is_right_or_known_to_be_lost() {
    for (missed, blinds) in [
        (0.0, LOW),
        (0.1, LOW),
        (0.3, LOW),
        (0.1, Blinds { small: 5, big: 10 }),
        (0.3, Blinds { small: 2000, big: 4000 }),
    ] {
        let (mut turns, mut lost) = (0, 0);
        for seed in 0..10_000 {
            match game(&mut Rng(seed), missed, blinds) {
                Ok(n) => turns += n,
                Err(_) => lost += 1,
            }
        }
        assert!(turns > 10_000, "{turns}");
        assert!(lost <= 200, "{lost} hands lost with {missed} missed");
    }
}

fn row(pairs: &[(usize, i64)]) -> [i64; 5] {
    let mut out = [0; 5];
    pairs.iter().for_each(|(s, v)| out[*s] = *v);
    out
}

#[test]
fn a_missing_blind_is_worked_out_from_the_last_hand() {
    for last in 0..6 {
        let (small, big) = ((last + 1) % 6, (last + 2) % 6);
        let shown: Vec<_> = [(small, 1), (big, 2)].into_iter().filter(|b| b.0 != ME).collect();
        let right = Hand::new(LOW, &row(&shown), Seats::all()).unwrap().order;
        for hidden in &shown {
            for caller in (0..5).filter(|s| *s != small && *s != big).map(Some).chain([None]) {
                let mut bets = row(&shown);
                bets[hidden.0] = 0;
                if let Some(caller) = caller {
                    bets[caller] = 2;
                }
                assert_eq!(deal(LOW, Some([last, small]), &bets).unwrap().order, right);
            }
        }
    }
}

#[test]
fn a_table_that_contradicts_the_last_hand_is_not_explained_away() {
    assert_eq!(deal(LOW, Some([0, 1]), &row(&[(4, 1), (2, 2)])), None);
    assert_eq!(deal(LOW, None, &row(&[(1, 1), (2, 2)])), None);
}

fn look(bets: &[(usize, i64)], stacks: [i64; 5], folded: &[usize], pot: i64, mine: bool) -> Reading {
    Reading { bets: row(bets), stacks, folded: folded.iter().copied().collect(), pot, mine }
}

#[test]
fn a_short_all_in_that_was_missed_is_given_to_the_right_player() {
    let mut h = Hand::new(LOW, &row(&[(3, 1), (4, 2)]), Seats::all()).unwrap(); // 5 is me, then 0, 1, 2
    h.see(&look(&[(3, 1), (4, 2)], [200, 200, 200, 13, 198], &[], 0, true)).unwrap();
    h.apply(ME, Move::Fold, None).unwrap();
    h.see(&look(&[(0, 5), (3, 1), (4, 2)], [195, 200, 200, 13, 198], &[], 0, false)).unwrap();
    h.see(&look(&[(0, 5), (2, 15), (3, 1), (4, 2)], [195, 200, 185, 13, 198], &[1], 0, false)).unwrap();
    // Seat 3 calls all-in with 13 more, 4 folds and 0 calls 10 more, all between two readings.
    h.see(&look(&[], [185, 200, 185, 0, 198], &[1, 4], 14 + 15 + 15 + 2, false)).unwrap();
    assert_eq!(h.hist[h.hist.len() - 3..], [(3, Move::Call), (4, Move::Fold), (0, Move::Call)]);
    assert!(h.allin == [3].into_iter().collect() && h.total[3] == 14);
}

#[test]
fn asking_ahead_does_not_give_the_callers_extra_chips() {
    let mut h = Hand::new(LOW, &row(&[(3, 1), (4, 2)]), Seats::all()).unwrap();
    h.apply(ME, Move::Raise(12), None).unwrap();
    let futures = h.futures(8);
    assert!(futures.is_empty()); // my turn only comes again after a raise
    let h = Hand::new(LOW, &row(&[(2, 1), (3, 2)]), Seats::all()).unwrap();
    let futures = h.futures(8);
    assert_eq!(futures.len(), 2); // seat 4 folds, or calls
    for future in futures {
        let start = [200, 200, 199, 198, 200, 200];
        let now = std::array::from_fn(|s| start[s] - (future.put[s] - h.put[s]));
        assert_eq!(future.starts(&now), [200; 6]);
    }
}

#[test]
fn bots_without_chips_are_left_out() {
    // Seats 1 and 4 went broke: 3 posts the small blind, I post the big one, 0 raises, 2 and 3 fold.
    let mut h = Hand::new(LOW, &row(&[(3, 1)]), [0, 2, 3, 5].into_iter().collect()).unwrap();
    let stacks = [194, 200, 199, 540, 200];
    h.see(&look(&[(0, 6), (3, 1)], stacks, &[2], 0, false)).unwrap();
    h.see(&look(&[(0, 6), (3, 1)], stacks, &[3], 0, true)).unwrap();
    assert_eq!(h.hist, [(0, Move::Raise(6)), (2, Move::Fold), (3, Move::Fold)]);
    assert!(h.turn() == Some(ME) && h.price() == 4 && h.button == 2);
    assert_eq!(h.seats.iter().collect::<Vec<_>>(), [0, 2, 3, 5]);
}

#[test]
fn a_late_label_is_not_taken_for_a_fold() {
    let blinds = [(1, 1), (2, 2)]; // 3 and 4 act before me
    let mut h = Hand::new(LOW, &row(&blinds), Seats::all()).unwrap();
    h.see(&look(&blinds, [200, 199, 198, 200, 200], &[], 0, false)).unwrap();
    h.see(&look(&blinds, [200, 199, 198, 200, 198], &[3], 0, true)).unwrap(); // 4 has paid 2, but shows no bet
    assert_eq!((h.turn(), h.hist.len()), (Some(4), 1));
    h.see(&look(&[(1, 1), (2, 2), (4, 2)], [200, 199, 198, 200, 198], &[3], 0, true)).unwrap();
    assert_eq!((h.turn(), h.hist.last()), (Some(ME), Some(&(4, Move::Call))));

    // Without the stacks it can only be seen afterwards.
    let mut h = Hand::new(LOW, &row(&blinds), Seats::all()).unwrap();
    h.see(&look(&blinds, [200, 199, 198, 200, 200], &[3], 0, true)).unwrap();
    assert_eq!(h.turn(), Some(ME));
    assert!(h.see(&look(&[(1, 1), (2, 2), (4, 2)], [200, 199, 198, 200, 198], &[3], 0, true)).is_err());
}

#[test]
fn a_blind_can_take_the_last_chips() {
    let seen = look(&[(0, 1), (1, 2)], [0, 198, 200, 200, 200], &[], 0, false);
    let mut h = Hand::new(LOW, &seen.bets, Seats::all()).unwrap();
    h.all_in_from_the_start(&seen);
    h.see(&look(&[(0, 1), (1, 2)], seen.stacks, &[2, 3, 4], 0, true)).unwrap();
    h.apply(ME, Move::Call, None).unwrap();
    h.see(&look(&[], [0, 198, 200, 200, 200], &[2, 3, 4], 5, true)).unwrap();
    assert!(h.live.has(0) && h.street == 1 && !h.queue.contains(&0));
    assert_eq!(h.hist.iter().filter(|m| m.0 == 0).count(), 0);
}
