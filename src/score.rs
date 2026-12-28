//! Scores what's heard against songs someone has labelled by ear.
//!
//! The recordings stay out of the repository. Put each `name.wav` (as
//! `/api/heard.wav` gives it) beside a `name.json`:
//!
//! ```json
//! {"bpm": 125, "one": 12.4, "key": "F major",
//!  "sections": [[0, "intro"], [31.2, "verse"], [62, "chorus"]]}
//! ```
//!
//! `one` is when any bar starts, in seconds, and sections are when each begins.
//! All but `sections` may be left out. Then:
//! `BIGLIGHT_SONGS=~/songs cargo test scores_songs -- --ignored --nocapture`

use serde::Deserialize;

use crate::beat::{BeatFinder, KickFinder};
use crate::form::Form;

const RATE: u32 = 8000;

#[derive(Deserialize)]
struct Label {
    bpm: Option<f64>,
    one: Option<f64>,
    key: Option<String>,
    sections: Vec<(f64, String)>,
}

/// What was made of it, each half second.
struct Moment {
    at: f64,
    bpm: Option<f64>,
    /// How far through the bar, in beats.
    into: Option<f64>,
    key: Option<String>,
    part: Option<String>,
}

fn hear(audio: &[f32]) -> Vec<Moment> {
    let (mut ear, mut finder, mut form) = (KickFinder::new(RATE), BeatFinder::new(), Form::new());
    let mut out = vec![];
    for (i, x) in audio.iter().enumerate() {
        form.feed(*x, ear.secs(), finder.beat());
        let kick = ear.feed(*x, *x);
        if let Some(o) = ear.onset() {
            finder.hear(o);
        }
        if let Some(k) = kick {
            finder.kick(k);
            form.kick(k.at);
        }
        if (i + 1) % (RATE as usize / 2) == 0 {
            let at = ear.secs();
            let beat = finder.beat();
            out.push(Moment {
                at,
                bpm: beat.map(|b| b.bpm),
                into: beat
                    .zip(form.place())
                    .map(|(b, p)| (b.beats_at(at) - p.top as f64).rem_euclid(p.per as f64)),
                key: form.harmony().key,
                part: form.part().map(|p| p.name),
            });
        }
    }
    out
}

/// Of the moments it applies to, how many are right, in percent.
fn percent(right: impl Iterator<Item = bool>) -> Option<u32> {
    let all: Vec<bool> = right.collect();
    let good = all.iter().filter(|r| **r).count();
    (!all.is_empty()).then(|| (100 * good / all.len()) as u32)
}

/// Tempo, the 1, the key, and which moments belong to the same section.
fn score(heard: &[Moment], label: &Label) -> [Option<u32>; 4] {
    // It can't know in the first few seconds.
    let late = || heard.iter().filter(|m| m.at > 10.0);
    let close = |a: f64, b: f64| (a / b - 1.0).abs() < 0.02;
    let bpm = label
        .bpm
        .and_then(|b| percent(late().map(|m| m.bpm.is_some_and(|x| close(x, b)))));
    let one = label.bpm.zip(label.one).and_then(|(bpm, one)| {
        percent(late().map(|m| {
            m.into.is_some_and(|into| {
                let real = ((m.at - one) * bpm / 60.0).rem_euclid(4.0);
                let off = (into - real).rem_euclid(4.0);
                off.min(4.0 - off) < 0.35
            })
        }))
    });
    let key = label.key.as_ref().and_then(|k| {
        percent(
            late()
                .filter(|m| m.at > 30.0)
                .map(|m| m.key.as_ref() == Some(k)),
        )
    });
    // Every two moments: are they alike, and does it say so? Half marks for
    // each of alike and not, so calling it all one section scores 50.
    let real = |t: f64| label.sections.iter().rev().find(|s| s.0 <= t).map(|s| &s.1);
    let named: Vec<_> = heard
        .iter()
        .filter_map(|m| Some((real(m.at)?, m.part.as_ref()?)))
        .collect();
    let pairs = |alike: bool| {
        percent(named.iter().enumerate().flat_map(|(i, a)| {
            let same = named[..i].iter().filter(move |b| (a.0 == b.0) == alike);
            same.map(move |b| (a.1 == b.1) == alike)
        }))
    };
    let parts = pairs(true).zip(pairs(false)).map(|(a, b)| (a + b) / 2);
    [bpm, one, key, parts]
}

fn show(name: &str, s: &[Option<u32>; 4]) {
    let of = |v: Option<u32>| v.map_or("-".into(), |v| format!("{v}%"));
    let [bpm, one, key, parts] = s.map(of);
    println!("{name:<24} tempo {bpm:>4}  the 1 {one:>4}  key {key:>4}  sections {parts:>4}");
}

#[test]
#[ignore = "needs your own labelled recordings"]
fn scores_songs() {
    let dir = std::env::var("BIGLIGHT_SONGS").expect("BIGLIGHT_SONGS: where the songs are");
    let mut songs: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    songs.sort();
    // All at once, or a dozen songs take minutes.
    let scored: Vec<_> = std::thread::scope(|s| {
        let each: Vec<_> = songs
            .iter()
            .map(|p| {
                s.spawn(move || {
                    let label: Label = serde_json::from_slice(&std::fs::read(p).unwrap())
                        .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
                    let raw = std::fs::read(p.with_extension("wav")).unwrap();
                    let audio: Vec<f32> = raw[44..]
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| i16::from_le_bytes(*c) as f32 / 32768.0)
                        .collect();
                    score(&hear(&audio), &label)
                })
            })
            .collect();
        each.into_iter().map(|t| t.join().unwrap()).collect()
    });
    for (p, s) in songs.iter().zip(&scored) {
        show(&p.file_stem().unwrap().to_string_lossy(), s);
    }
    let mean = |i: usize| {
        let v: Vec<u32> = scored.iter().filter_map(|s| s[i]).collect();
        (!v.is_empty()).then(|| v.iter().sum::<u32>() / v.len() as u32)
    };
    show("ALL", &[mean(0), mean(1), mean(2), mean(3)]);
}

#[test]
fn marks_fairly() {
    let label = Label {
        bpm: Some(120.0),
        one: Some(0.0),
        key: Some("F major".into()),
        sections: vec![
            (0.0, "verse".into()),
            (40.0, "chorus".into()),
            (80.0, "verse".into()),
        ],
    };
    let made = |late: f64, one_part: bool| -> Vec<Moment> {
        (1..240)
            .map(|i| {
                let at = i as f64 / 2.0;
                let chorus = (40.0..80.0).contains(&at) && !one_part;
                Moment {
                    at,
                    bpm: Some(120.0),
                    into: Some((at * 2.0 + late).rem_euclid(4.0)),
                    key: Some("F major".into()),
                    part: Some(if chorus { "B" } else { "A" }.into()),
                }
            })
            .collect()
    };
    assert_eq!(score(&made(0.0, false), &label), [Some(100); 4]);
    assert_eq!(
        score(&made(1.0, true), &label),
        [Some(100), Some(0), Some(100), Some(50)]
    );
}
