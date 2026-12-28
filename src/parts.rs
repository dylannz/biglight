//! The parts of a song: which bit is the chorus, and when it comes back.
//!
//! Every bar is compared with every other, by its notes and its sound. Bars
//! of the same part are alike to the same other bars, wherever the chords
//! are joined, so the song is cut where that changes and the pieces that match
//! get the same name. The whole song so far is read again at each bar, since
//! a part is clearer once it has been round twice. That's slow to notice a
//! change, so the last few bars are also checked against the parts already
//! known: something heard before is spotted in a bar or three.

use std::collections::VecDeque;

/// Bars remembered, and how long for in seconds: songs change.
const KEEP: usize = 160;
const SECS: f64 = 300.0;
/// Bars compared at a time.
const WIDE: usize = 4;
/// How far either way a pattern may be joined.
const SLIDE: usize = 4;
/// Bars either side of a bar that can't fairly be compared with it: there's no
/// sliding past itself.
const BESIDE: usize = WIDE + SLIDE;
/// The least that the middling pair of bars can differ by: in one long loop
/// they're all alike, and what's left is noise.
const FAR: f32 = 0.5;
/// Bars heard before it says anything.
const ENOUGH: usize = 24;
/// What it costs to cut the song once more.
const CUT: f32 = 0.6;
/// Parts nearer than this are the same one.
const SAME: f32 = 0.34;
/// Bands under this are drums and bass, much the same all through.
const VOICES: usize = 4;
/// How much louder (dB) than the other parts a chorus is.
const FULLER: f32 = 0.4;
/// Bars before a guess at a new part is believed, and a known one.
const NEW_FOR: u32 = 3;
const KNOWN_FOR: u32 = 2;
/// Bars a part lasts at least.
const LEAST: usize = 4;
/// And before it can say it has moved on again.
const HOLD: u32 = 8;

/// Bars that are nothing like the ones before them, to call it a new part before
/// knowing which, and how many before are looked through.
const TURNED: usize = 3;
const LOOK_BACK: usize = 8;
/// How unlike all of those they must be, against how unlike each other bars
/// have been, and at least.
const STRANGER: f32 = 1.6;
const STRANGE: f32 = 1.2;
/// How far apart two prints are before it means anything, and then how much
/// further is as much as a bar and its usual repeat. Prints wander within a
/// part, and counting that hides what the notes say.
const ALIKE: f32 = 0.3;
const PRINT: f32 = 0.25;

/// When a bar ended, its notes and its sound.
pub type RawBar = (f64, [f32; 12], Vec<f32>);

struct Bar {
    at: f64,
    chord: [f32; 12],
    sound: Vec<f32>,
    /// What the trained ears made of it, if they're there.
    print: Vec<f32>,
    /// Which part it was last taken for.
    part: Option<usize>,
}

impl Bar {
    fn new(at: f64, chord: [f32; 12], sound: Vec<f32>, part: Option<usize>) -> Self {
        let size = chord.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        Self {
            at,
            chord: chord.map(|x| x / size),
            sound,
            print: vec![],
            part,
        }
    }
}

/// What part of the song it is.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Part {
    /// Which it is, for as long as the song is remembered.
    #[serde(skip)]
    pub id: usize,
    /// A for the first heard, then B.
    pub name: String,
    /// What it most likely is: chorus, verse, or nothing certain.
    pub kind: Option<&'static str>,
    /// Bars into it, and times it has come round.
    pub bars: u32,
    pub times: u32,
    /// The song so far, as each part and its length in bars.
    pub song: Vec<(String, u32)>,
}

#[derive(Default)]
pub struct Parts {
    bars: Vec<Bar>,
    names: usize,
    /// The names in the order they were first told of: A, B, C.
    told: Vec<usize>,
    /// The part it's in, and the bar that began.
    now: Option<usize>,
    since: usize,
    held: u32,
    guess: Option<(usize, u32)>,
    /// How many times it has turned to something new, and the bar it last did.
    turns: u32,
    turned: usize,
    /// When each print was heard: a little after its bar is over.
    prints: VecDeque<(f64, Vec<f32>)>,
}

type Grid = Vec<Vec<f32>>;

fn letter(i: usize) -> String {
    ((b'A' + (i % 26) as u8) as char).to_string()
}

fn mean(v: impl Iterator<Item = f32>) -> f32 {
    let (sum, n) = v.fold((0.0, 0.0), |(s, n), x| (s + x, n + 1.0));
    sum / f32::max(n, 1.0)
}

/// How unlike two bars are: about 1 for one bar and its usual repeat.
fn unlike(a: &Bar, b: &Bar) -> f32 {
    let dot: f32 = a.chord.iter().zip(&b.chord).map(|(a, b)| a * b).sum();
    let sound = mean(a.sound.iter().zip(&b.sound).map(|(a, b)| (a - b).powi(2)));
    let print: f32 = a.print.iter().zip(&b.print).map(|(a, b)| a * b).sum();
    let print = if a.print.is_empty() || b.print.is_empty() {
        0.0
    } else {
        (1.0 - print - ALIKE).max(0.0) / PRINT
    };
    (1.0 - dot) / 0.12 + sound.sqrt() / 4.0 + print
}

/// How unlike each run of bars is to each other, joined where they fit best.
fn compare(bars: &[Bar]) -> Grid {
    let n = bars.len();
    let mut each = vec![vec![0f32; n]; n];
    for i in 0..n {
        for j in 0..i {
            each[i][j] = unlike(&bars[i], &bars[j]);
            each[j][i] = each[i][j];
        }
    }
    let m = n + 1 - WIDE;
    let run = |i: usize, j: usize| (0..WIDE).map(|q| each[i + q][j + q]).sum::<f32>() / WIDE as f32;
    let runs: Grid = (0..m)
        .map(|i| (0..m).map(|j| run(i, j)).collect())
        .collect();
    // The nearest to run i, of those about j.
    let near = |i: usize, j: usize| {
        // As many to choose from at the ends as in the middle.
        let from = j.saturating_sub(SLIDE).min(m.saturating_sub(2 * SLIDE + 1));
        let about = from..(from + 2 * SLIDE + 1).min(m);
        let about = about.filter(|k| k.abs_diff(i) >= WIDE);
        about.map(|k| runs[i][k]).fold(9.0, f32::min)
    };
    let fit: Grid = (0..m)
        .map(|i| (0..m).map(|j| (near(i, j) + near(j, i)) / 2.0).collect())
        .collect();
    // Against the middling pair. Next to itself says nothing: fill that in.
    let mut all: Vec<f32> = vec![];
    for (i, row) in fit.iter().enumerate() {
        all.extend(
            row.iter()
                .enumerate()
                .filter(|(j, _)| j.abs_diff(i) >= BESIDE)
                .map(|x| x.1),
        );
    }
    if all.is_empty() {
        return vec![vec![1.0; m]; m];
    }
    let mid = all.len() / 2;
    let mid = all.select_nth_unstable_by(mid, f32::total_cmp).1.max(FAR);
    fit.iter()
        .enumerate()
        .map(|(i, row)| {
            let far = |j: &usize| j.abs_diff(i) >= BESIDE;
            let of = |j: usize| (row[j] / mid).clamp(0.0, 2.0);
            let about = i.saturating_sub(2 * BESIDE)..(i + 2 * BESIDE + 1).min(m);
            let fill = mean(about.filter(far).map(of));
            (0..m).map(|j| if far(&j) { of(j) } else { fill }).collect()
        })
        .collect()
}

/// Cut the rows into runs that are alike, as few as will do.
fn cut(rows: &Grid) -> Vec<(usize, usize)> {
    let n = rows.len();
    let mut sums = vec![vec![0f32; n]];
    let mut squares = vec![0f32];
    for (i, row) in rows.iter().enumerate() {
        sums.push(sums[i].iter().zip(row).map(|(a, b)| a + b).collect());
        squares.push(squares[i] + mean(row.iter().map(|x| x * x)));
    }
    // Few bars are more likely to look different by chance.
    let price = CUT * (1.0 + 10.0 / n as f32);
    let spread = |a: usize, b: usize| {
        let sum = mean(sums[a].iter().zip(&sums[b]).map(|(a, b)| (b - a).powi(2)));
        squares[b] - squares[a] - sum / (b - a) as f32
    };
    let mut best = vec![f32::MAX; n + 1];
    let mut from = vec![0; n + 1];
    best[0] = 0.0;
    for b in LEAST..=n {
        for a in 0..=b - LEAST {
            let v = if best[a] == f32::MAX {
                continue;
            } else {
                best[a] + spread(a, b) + price
            };
            if v < best[b] {
                best[b] = v;
                from[b] = a;
            }
        }
    }
    let mut out = vec![];
    let mut b = n;
    while b > 0 {
        out.push((from[b], b));
        b = from[b];
    }
    out.reverse();
    out
}

/// Put the pieces that match together: which group each piece is in.
fn group(rows: &Grid, pieces: &[(usize, usize)]) -> Vec<usize> {
    let mut groups: Vec<Vec<usize>> = (0..pieces.len()).map(|i| vec![i]).collect();
    // How a group compares with each bar, where that's known: not with itself.
    let middle = |g: &[usize]| -> Vec<Option<f32>> {
        let bars = || g.iter().flat_map(|p| pieces[*p].0..pieces[*p].1);
        (0..rows.len())
            .map(|j| {
                let far = || bars().filter(move |i| i.abs_diff(j) >= BESIDE);
                far().next()?;
                Some(mean(far().map(|i| rows[i][j])))
            })
            .collect()
    };
    loop {
        let middles: Vec<_> = groups.iter().map(|g| middle(g)).collect();
        let size = |g: &[usize]| g.iter().map(|p| pieces[*p].1 - pieces[*p].0).sum::<usize>();
        let mut best = (1.0, 0, 0);
        for x in 0..groups.len() {
            for y in 0..x {
                let both = middles[x].iter().zip(&middles[y]);
                let far = mean(both.filter_map(|(a, b)| Some(((*a)? - (*b)?).powi(2))));
                // A short piece is a rough sample: allow it more.
                let few = size(&groups[x]).min(size(&groups[y])) as f32;
                let far = far.sqrt() / (SAME * (1.0 + 3.0 / few));
                if far < best.0 {
                    best = (far, x, y);
                }
            }
        }
        if best.1 == best.2 {
            break;
        }
        let x = groups.remove(best.1);
        groups[best.2].extend(x);
    }
    let mut out = vec![0; pieces.len()];
    for (i, g) in groups.iter().enumerate() {
        for p in g {
            out[*p] = i;
        }
    }
    out
}

impl Parts {
    /// Another bar, over at `at` seconds.
    pub fn bar(&mut self, at: f64, chord: [f32; 12], sound: Vec<f32>) {
        self.bars.push(Bar::new(at, chord, sound, self.now));
        // The last couple may have had some still to come.
        self.put_prints(self.bars.len().saturating_sub(3));
        self.look_for_a_turn();
        self.next(at);
    }

    /// What the trained ears made of a moment.
    pub fn print(&mut self, at: f64, like: Vec<f32>) {
        self.prints.push_back((at, like));
        while self.prints.front().is_some_and(|p| at - p.0 > SECS) {
            self.prints.pop_front();
        }
    }

    /// Give bars from `from` on their prints. One without takes the nearest, as
    /// a bar with none would seem more like every other.
    fn put_prints(&mut self, from: usize) {
        for i in from..self.bars.len() {
            let to = self.bars[i].at;
            let began = match i {
                0 => to - 2.0,
                _ => self.bars[i - 1].at,
            };
            let a = self.prints.partition_point(|p| p.0 <= began);
            let b = self.prints.partition_point(|p| p.0 <= to).max(a);
            let last = self.prints.len();
            let (a, b) = if a < b {
                (a, b)
            } else {
                (a.min(last).saturating_sub(1), a.max(1).min(last))
            };
            let mut sum: Vec<f32> = vec![];
            for (_, p) in self.prints.range(a..b) {
                sum.resize(p.len(), 0.0);
                sum.iter_mut().zip(p).for_each(|(s, p)| *s += p);
            }
            let size = sum.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
            sum.iter_mut().for_each(|x| *x /= size);
            self.bars[i].print = sum;
        }
    }

    /// Reading the whole song takes a while to be sure of a new part. This only
    /// asks if the last few bars are each unlike anything just before them, so
    /// it's known a few bars in, though not which part it is.
    fn look_for_a_turn(&mut self) {
        let n = self.bars.len();
        if n < TURNED + 2 * LOOK_BACK || self.turns > 0 && n - self.turned < TURNED + LOOK_BACK {
            return;
        }
        let nearest = |i: usize, from: usize| {
            let old = self.bars[from - LOOK_BACK..from].iter();
            old.map(|b| unlike(&self.bars[i], b)).fold(9.0, f32::min)
        };
        let began = n - TURNED;
        let usual = mean((began - LOOK_BACK..began).map(|i| nearest(i, i)));
        let over = (usual * STRANGER).max(STRANGE);
        if (began..n).all(|i| nearest(i, began) > over) {
            self.turns += 1;
            self.turned = began;
        }
    }

    /// How many times it has turned to something new, and the bars since.
    pub fn turn(&self) -> Option<(u32, u32)> {
        let since = self.bars.len().saturating_sub(self.turned) as u32;
        (self.turns > 0).then_some((self.turns, since))
    }

    /// The bars all over again, having been counted wrong. Parts keep the names
    /// they had, going by when they were.
    pub fn recount(&mut self, bars: Vec<RawBar>) {
        let began = self.bars.get(self.since).map_or(0.0, |b| b.at);
        let turned = self.bars.get(self.turned).map_or(0.0, |b| b.at);
        let old = std::mem::take(&mut self.bars);
        let was = |at: f64| {
            let near = old
                .iter()
                .min_by(|a, b| (a.at - at).abs().total_cmp(&(b.at - at).abs()));
            near.and_then(|b| b.part).or(self.now)
        };
        let new = bars
            .into_iter()
            .map(|(at, c, s)| Bar::new(at, c, s, was(at)));
        self.bars = new.collect();
        self.put_prints(0);
        let Some(at) = self.bars.last().map(|b| b.at) else {
            return;
        };
        let after = self.bars.iter().take_while(|b| b.at < began - 0.5).count();
        self.since = after.min(self.bars.len() - 1);
        let after = self.bars.iter().take_while(|b| b.at < turned - 0.5).count();
        self.turned = after;
        self.next(at);
    }

    fn next(&mut self, at: f64) {
        let old = self.bars.iter().take_while(|b| at - b.at > SECS).count();
        let old = old.max(self.bars.len().saturating_sub(KEEP));
        self.bars.drain(..old);
        self.turned = self.turned.saturating_sub(old);
        self.since = self.since.saturating_sub(old);
        if self.now.is_none() {
            self.now = Some(0);
            self.names = 1;
            self.bars.iter_mut().for_each(|b| b.part = Some(0));
        }
        if self.bars.len() < ENOUGH {
            return;
        }
        self.read();
        self.decide();
        for (p, _) in self.now.map(|n| self.song(n)).unwrap_or_default() {
            if !self.told.contains(&p) {
                self.told.push(p);
            }
        }
    }

    /// Read the whole song again.
    fn read(&mut self) {
        let rows = compare(&self.bars);
        let pieces = cut(&rows);
        let groups = group(&rows, &pieces);
        // Keep the names they had, by which bars had them.
        let count = groups.iter().max().map_or(0, |m| m + 1);
        // Old bars have been read many times over, so they say most.
        let n = self.bars.len();
        let mut shared: Vec<(usize, usize, usize)> = vec![];
        for g in 0..count {
            for name in 0..self.names {
                let mine = pieces.iter().zip(&groups).filter(|(_, x)| **x == g);
                let same = mine
                    .flat_map(|(p, _)| p.0..p.1)
                    .filter(|i| self.bars[*i].part == Some(name))
                    .map(|i| (n - i).min(40))
                    .sum();
                shared.push((same, g, name));
            }
        }
        shared.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
        let mut called: Vec<Option<usize>> = vec![None; count];
        for (same, g, name) in shared {
            if same > 0 && called[g].is_none() && !called.contains(&Some(name)) {
                called[g] = Some(name);
            }
        }
        for c in called.iter_mut().filter(|c| c.is_none()) {
            *c = Some(self.names);
            self.names += 1;
        }
        // A run of bars is called after its middle.
        let last = rows.len() - 1;
        let mut piece = 0;
        for i in 0..self.bars.len() {
            let row = i.saturating_sub(WIDE / 2 - 1).min(last);
            while pieces[piece].1 <= row {
                piece += 1;
            }
            self.bars[i].part = called[groups[piece]];
        }
    }

    /// How near the last few bars are to somewhere in a part, not counting them.
    fn nearest(&self, part: usize) -> f32 {
        const LAST: usize = 3;
        let n = self.bars.len();
        (LAST - 1..n - 2 * LAST)
            .filter(|j| (0..LAST).all(|q| self.bars[j - q].part == Some(part)))
            .map(|j| mean((0..LAST).map(|q| unlike(&self.bars[n - 1 - q], &self.bars[j - q]))))
            .fold(9.0, f32::min)
    }

    /// Which part it's in now: only a change that lasts counts.
    fn decide(&mut self) {
        let Some(now) = self.now else {
            return;
        };
        self.held += 1;
        let n = self.bars.len();
        let read = self.bars[n - 1].part.unwrap_or(now);
        let known = |p: usize| {
            self.bars[..n - 4]
                .iter()
                .filter(|b| b.part == Some(p))
                .count()
                >= LEAST
        };
        let mut guess = read;
        // Nothing new, or something it can't place: does it match one before?
        if read == now || !known(read) {
            let mine = self.nearest(now);
            let other = (0..self.names)
                .filter(|p| *p != now && *p != read && known(*p))
                .map(|p| (self.nearest(p), p))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((near, p)) = other {
                if near < mine * 0.5 {
                    guess = p;
                }
            }
        }
        if guess == now {
            self.guess = None;
            // It may have begun earlier or later than first thought.
            let run = self.bars.iter().rev().take_while(|b| b.part == Some(now));
            self.since = (n - run.count()).min(n - 1);
            return;
        }
        let for_ = match self.guess {
            Some((g, k)) if g == guess => k + 1,
            _ => 1,
        };
        self.guess = Some((guess, for_));
        let needs = if known(guess) { KNOWN_FOR } else { NEW_FOR };
        if for_ >= needs && self.held >= HOLD {
            self.now = Some(guess);
            self.held = 0;
            self.since = n - for_ as usize;
            self.guess = None;
        }
    }

    /// The song so far: each part, and for how many bars.
    fn song(&self, now: usize) -> Vec<(usize, u32)> {
        let mut song: Vec<(usize, u32)> = vec![];
        for (i, b) in self.bars.iter().enumerate() {
            let p = if i >= self.since {
                now
            } else {
                b.part.unwrap_or(now)
            };
            match song.last_mut() {
                Some((last, k)) if *last == p => *k += 1,
                _ => song.push((p, 1)),
            }
        }
        // A few bars between is where one runs into the next.
        let mut i = 0;
        while i + 1 < song.len() {
            if song[i].1 <= LEAST as u32 {
                song[i + 1].1 += song[i].1;
                song.remove(i);
            } else if song[i].0 == song[i + 1].0 {
                song[i].1 += song[i + 1].1;
                song.remove(i + 1);
            } else {
                i += 1;
            }
        }
        song
    }

    pub fn now(&self) -> Option<Part> {
        let now = self.now.filter(|_| self.bars.len() >= ENOUGH)?;
        let song = self.song(now);
        let bars = |p: usize| song.iter().filter(|s| s.0 == p).map(|s| s.1).sum::<u32>();
        let times = |p: usize| song.iter().filter(|s| s.0 == p && s.1 >= 4).count() as u32;
        let loud = |p: usize| {
            mean(
                self.bars
                    .iter()
                    .filter(|b| b.part == Some(p))
                    .map(|b| mean(b.sound.iter().skip(VOICES).copied())),
            )
        };
        let long: Vec<usize> = (0..self.names).filter(|p| bars(*p) >= 8).collect();
        // A chorus comes back, and is the fullest thing that does.
        let chorus = long
            .iter()
            .copied()
            .filter(|p| times(*p) >= 2 && long.len() > 1)
            .max_by(|a, b| loud(*a).total_cmp(&loud(*b)))
            .filter(|c| long.iter().all(|p| p == c || loud(*p) + FULLER < loud(*c)));
        let verse = long
            .iter()
            .copied()
            .filter(|p| chorus.is_some_and(|c| c != *p && loud(*p) > loud(c) - 6.0))
            .max_by_key(|p| bars(*p));
        let letter = |p: usize| letter(self.told.iter().position(|t| *t == p).unwrap_or(p));
        Some(Part {
            id: now,
            name: letter(now),
            kind: match Some(now) {
                p if p == chorus => Some("chorus"),
                p if p == verse => Some("verse"),
                _ => None,
            },
            bars: (self.bars.len() - self.since) as u32,
            times: times(now).max(1),
            song: song.iter().map(|(p, k)| (letter(*p), *k)).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_something_new_three_bars_in() {
        let mut p = Parts::default();
        let mut turned = vec![];
        for bar in 0..60 {
            let mut chord = [0.1; 12];
            // New chords from bar 26, and one odd bar at 40.
            let notes = match bar {
                40 => [1, 1, 1, 1],
                26.. => [3, 8, 10, 6],
                _ => [0, 5, 7, 9],
            };
            chord[notes[bar % 4]] = 1.0;
            let was = p.turn().map(|t| t.0);
            p.bar((bar + 1) as f64 * 2.0, chord, vec![-20.0; 8]);
            if p.turn().map(|t| t.0) != was {
                turned.push((bar, p.turn().unwrap().1));
            }
        }
        assert_eq!(turned, [(28, 3)]);
    }

    #[test]
    fn the_ears_tell_parts_with_the_same_notes_apart() {
        let play = |ears: bool| {
            let mut p = Parts::default();
            for bar in 0..64 {
                let at = (bar + 1) as f64 * 2.0;
                let b = (bar / 16) % 2;
                for q in 0..4 {
                    let like = if b == 0 {
                        vec![1.0, 0.2]
                    } else {
                        vec![0.2, 1.0]
                    };
                    if ears {
                        p.print(at - 1.9 + q as f64 * 0.5, like);
                    }
                }
                let mut chord = [0.1; 12];
                chord[[0, 5, 7, 9][bar % 4]] = 1.0;
                p.bar(at, chord, vec![-20.0; 8]);
            }
            p.now().unwrap().song
        };
        assert_eq!(play(false).len(), 1);
        let song = play(true);
        assert_eq!(song.len(), 4, "{song:?}");
        assert!(song.iter().all(|s| s.1.abs_diff(16) <= 3), "{song:?}");
        assert!(song[0].0 == song[2].0 && song[0].0 != song[1].0);
    }

    /// Bars of chords (by root) at a loudness, none quite like another.
    fn play(
        parts: &mut Parts,
        at: &mut f64,
        chords: &[usize],
        loud: f32,
        bars: usize,
    ) -> Vec<Option<Part>> {
        let mut seed = (*at * 10.0) as u32 + 7;
        let mut some = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        (0..bars)
            .map(|i| {
                let root = chords[i % chords.len()];
                let mut chord = [0f32; 12];
                chord.iter_mut().for_each(|c| *c = 0.15 + 0.25 * some());
                for up in [0, 4, 7] {
                    chord[(root + up) % 12] += 1.0 - 0.2 * some();
                }
                *at += 2.0;
                parts.bar(*at, chord, (0..10).map(|_| loud + 2.0 * some()).collect());
                parts.now()
            })
            .collect()
    }

    #[test]
    fn knows_the_chorus_when_it_comes_back() {
        let (mut p, mut t) = (Parts::default(), 0.0);
        let (verse, chorus): (&[usize], &[usize]) = (&[9, 2, 9, 4], &[0, 7, 5, 7]);
        play(&mut p, &mut t, verse, -40.0, 16);
        play(&mut p, &mut t, chorus, -37.0, 8);
        play(&mut p, &mut t, verse, -40.0, 16);
        let back = play(&mut p, &mut t, chorus, -37.0, 8);
        let song = back.last().unwrap().clone().unwrap();
        assert_eq!(
            (song.name.as_str(), song.kind, song.times),
            ("B", Some("chorus"), 2),
            "{song:?}"
        );
        // Soon, too.
        let when = back
            .iter()
            .position(|b| b.as_ref().unwrap().name == "B")
            .unwrap();
        assert!(when < 8, "{when} bars");
        let shape: Vec<&str> = song.song.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(shape, ["A", "B", "A", "B"], "{song:?}");
        let verse = play(&mut p, &mut t, verse, -40.0, 8);
        let verse = verse.last().unwrap().clone().unwrap();
        assert_eq!(
            (verse.name.as_str(), verse.kind),
            ("A", Some("verse")),
            "{verse:?}"
        );
    }

    #[test]
    fn one_loop_is_one_part() {
        let (mut p, mut t) = (Parts::default(), 0.0);
        let heard = play(&mut p, &mut t, &[0, 0, 0, 0, 5, 5, 5, 3], -40.0, 100);
        let mut names: Vec<_> = heard.iter().flatten().map(|h| h.name.clone()).collect();
        names.dedup();
        assert_eq!(names, ["A"]);
    }

    #[test]
    fn remembers_five_minutes_at_most() {
        let (mut p, mut t) = (Parts::default(), 0.0);
        play(&mut p, &mut t, &[9, 2, 9, 4], -40.0, 20);
        let last = play(&mut p, &mut t, &[0, 7, 5, 7], -37.0, 170)
            .pop()
            .unwrap()
            .unwrap();
        assert_eq!(last.song.len(), 1, "{last:?}");
        assert!(p.bars.len() <= 160);
    }
}
