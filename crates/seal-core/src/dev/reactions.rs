use std::collections::VecDeque;

use rand::Rng;

use crate::pet::{Pet, SoundCue};

use super::core::{truncate_chars, DevEvent};

pub const DEV_QUEUE_CAP: usize = 20;
pub const DEV_PACE_MS: u64 = 1150;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reaction {
    pub clip: &'static str,
    pub toast: String,
    pub happiness: i32,
    pub xp: u64,
    pub coins: i64,
    pub sfx: SoundCue,
}

impl Default for Reaction {
    fn default() -> Self {
        Self {
            clip: "bubble",
            toast: "Bir şey oldu ama tam anlamadım 🐟".to_owned(),
            happiness: 0,
            xp: 0,
            coins: 0,
            sfx: SoundCue::Blip,
        }
    }
}

fn pick_line<'a, R: Rng + ?Sized>(lines: &'a [&'a str], rng: &mut R) -> &'a str {
    let idx = ((rng.gen::<f64>() * lines.len() as f64).floor() as usize).min(lines.len() - 1);
    lines[idx]
}

const COMMIT_LINES: &[&str] = &["Yeni commit: {subject} 🎉", "Commit geldi: {subject} ✨"];
const BRANCH_LINES: &[&str] = &["Dal değişti: {from} → {to} 🌿", "Yeni dal: {to}"];
const UPSTREAM_LINES: &[&str] = &["Upstream değişti: {to} 🔗"];
const PUSH_LINES: &[&str] = &[
    "Push! {count} commit uzaklaştı 🚀",
    "{count} commit sunucuya gitti 🎉",
];
const UNPUSHED_LINES: &[&str] = &[
    "{count} commit push bekliyor 🐟",
    "Yerelde {count} commit birikti · push?",
];
const DIRTY_LINES: &[&str] = &[
    "{count} dosya değişti · commit zamanı 🐟",
    "{count} dosya bekliyor · unutma, commitle 🧊",
    "Yeni değişiklikler var ({count}) · kaydetmeyi unutma",
];
const CLEAN_LINES: &[&str] = &[
    "Çalışma ağacı tertemiz ✨",
    "Temiz repo, temiz kafa 🧼",
    "Hiç değişiklik yok, hazırsın 🐟",
];
const BUILD_OK_LINES: &[&str] = &[
    "{label} derlendi · build başarılı 🎉",
    "Build tamam: {label} ✅",
];
const BUILD_FAIL_LINES: &[&str] = &[
    "{label} build patladı · beraber düzeltiriz 🧊",
    "Build kırmızı: {label} · sakin ol",
];
const TEST_OK_LINES: &[&str] = &["{label} testleri geçti 🎉", "Testler yeşil: {label} ✅"];
const TEST_FAIL_LINES: &[&str] = &[
    "{label} testleri kırmızı · hata ayıklama zamanı 🐟",
    "Test patladı: {label} 🧊",
];
const DEPLOY_OK_LINES: &[&str] = &["{label} yayında 🚀", "Deploy başarılı: {label} 🎉"];
const DEPLOY_FAIL_LINES: &[&str] = &["{label} deploy patladı · loglara bakalım 🧊"];

pub fn reaction_for(event: Option<&DevEvent>) -> Reaction {
    let mut rng = rand::thread_rng();
    reaction_for_with_rng(event, &mut rng)
}

pub fn reaction_for_with_rng<R: Rng + ?Sized>(event: Option<&DevEvent>, rng: &mut R) -> Reaction {
    let Some(event) = event else {
        return Reaction::default();
    };

    match event {
        DevEvent::Commit { subject, .. } => {
            let clean_subject = truncate_chars(
                if subject.is_empty() {
                    "isimsiz commit"
                } else {
                    subject.as_str()
                },
                80,
            );
            let toast = pick_line(COMMIT_LINES, rng).replace("{subject}", &clean_subject);
            Reaction {
                clip: "celebrate",
                toast,
                happiness: 6,
                xp: 3,
                coins: 1,
                sfx: SoundCue::Happy,
            }
        }
        DevEvent::Branch { from, to } => {
            let from_str = if from.is_empty() { "?" } else { from.as_str() };
            let to_str = if to.is_empty() { "?" } else { to.as_str() };
            let toast = pick_line(BRANCH_LINES, rng)
                .replace("{from}", from_str)
                .replace("{to}", to_str);
            Reaction {
                clip: "spin",
                toast,
                happiness: 3,
                xp: 1,
                coins: 0,
                sfx: SoundCue::Blip,
            }
        }
        DevEvent::Upstream { to, .. } => {
            let to_str = if to.is_empty() { "?" } else { to.as_str() };
            Reaction {
                clip: "bubble",
                toast: UPSTREAM_LINES[0].replace("{to}", to_str),
                happiness: 1,
                xp: 0,
                coins: 0,
                sfx: SoundCue::Blip,
            }
        }
        DevEvent::Push { count, .. } => {
            let n = if *count == 0 { 1 } else { *count };
            Reaction {
                clip: "clap",
                toast: pick_line(PUSH_LINES, rng).replace("{count}", &n.to_string()),
                happiness: 5,
                xp: 2,
                coins: 1,
                sfx: SoundCue::Happy,
            }
        }
        DevEvent::Unpushed { count } => {
            let n = if *count == 0 { 1 } else { *count };
            Reaction {
                clip: "look_right",
                toast: pick_line(UNPUSHED_LINES, rng).replace("{count}", &n.to_string()),
                happiness: 0,
                xp: 0,
                coins: 0,
                sfx: SoundCue::Blip,
            }
        }
        DevEvent::Dirty { count, .. } => {
            let n = if *count == 0 { 1 } else { *count };
            Reaction {
                clip: "look_left",
                toast: pick_line(DIRTY_LINES, rng).replace("{count}", &n.to_string()),
                happiness: 0,
                xp: 0,
                coins: 0,
                sfx: SoundCue::Blip,
            }
        }
        DevEvent::Clean => Reaction {
            clip: "happy",
            toast: pick_line(CLEAN_LINES, rng).to_owned(),
            happiness: 3,
            xp: 1,
            coins: 0,
            sfx: SoundCue::Happy,
        },
        DevEvent::Build { ok, label, .. } => {
            let lbl = if label.is_empty() {
                "build"
            } else {
                label.as_str()
            };
            if *ok {
                Reaction {
                    clip: "celebrate",
                    toast: pick_line(BUILD_OK_LINES, rng).replace("{label}", lbl),
                    happiness: 8,
                    xp: 3,
                    coins: 2,
                    sfx: SoundCue::Happy,
                }
            } else {
                Reaction {
                    clip: "sad",
                    toast: pick_line(BUILD_FAIL_LINES, rng).replace("{label}", lbl),
                    happiness: -4,
                    xp: 1,
                    coins: 0,
                    sfx: SoundCue::Sad,
                }
            }
        }
        DevEvent::Test { ok, label, .. } => {
            let lbl = if label.is_empty() {
                "test"
            } else {
                label.as_str()
            };
            if *ok {
                Reaction {
                    clip: "clap",
                    toast: pick_line(TEST_OK_LINES, rng).replace("{label}", lbl),
                    happiness: 7,
                    xp: 2,
                    coins: 2,
                    sfx: SoundCue::Happy,
                }
            } else {
                Reaction {
                    clip: "annoyed",
                    toast: pick_line(TEST_FAIL_LINES, rng).replace("{label}", lbl),
                    happiness: -2,
                    xp: 1,
                    coins: 0,
                    sfx: SoundCue::Sad,
                }
            }
        }
        DevEvent::Deploy { ok, label, .. } => {
            let lbl = if label.is_empty() {
                "deploy"
            } else {
                label.as_str()
            };
            if *ok {
                Reaction {
                    clip: "celebrate",
                    toast: pick_line(DEPLOY_OK_LINES, rng).replace("{label}", lbl),
                    happiness: 9,
                    xp: 4,
                    coins: 3,
                    sfx: SoundCue::Happy,
                }
            } else {
                Reaction {
                    clip: "dizzy",
                    toast: DEPLOY_FAIL_LINES[0].replace("{label}", lbl),
                    happiness: -3,
                    xp: 1,
                    coins: 0,
                    sfx: SoundCue::Sad,
                }
            }
        }
        DevEvent::Note { text } => {
            let raw = if text.is_empty() {
                "Not alındı 🐟"
            } else {
                text.as_str()
            };
            Reaction {
                clip: "bubble",
                toast: truncate_chars(raw, 180),
                happiness: 0,
                xp: 0,
                coins: 0,
                sfx: SoundCue::Blip,
            }
        }
    }
}

pub fn describe_event(event: Option<&DevEvent>) -> String {
    let Some(event) = event else {
        return "—".to_owned();
    };
    match event {
        DevEvent::Build { ok, label, .. } => format!(
            "build {} · {}",
            if *ok { "başarılı" } else { "başarısız" },
            if label.is_empty() { "is" } else { label }
        ),
        DevEvent::Test { ok, label, .. } => format!(
            "test {} · {}",
            if *ok { "geçti" } else { "kaldı" },
            if label.is_empty() { "is" } else { label }
        ),
        DevEvent::Deploy { ok, label, .. } => format!(
            "deploy {} · {}",
            if *ok { "başarılı" } else { "başarısız" },
            if label.is_empty() { "is" } else { label }
        ),
        DevEvent::Commit { hash, .. } => format!("commit {hash}").trim().to_owned(),
        DevEvent::Dirty { count, .. } => format!("{count} dosya değişti"),
        DevEvent::Clean => "çalışma ağacı temiz".to_owned(),
        DevEvent::Push { count, .. } => {
            let n = if *count == 0 { 1 } else { *count };
            format!("push · {n} commit")
        }
        DevEvent::Unpushed { count } => {
            let n = if *count == 0 { 1 } else { *count };
            format!("{n} commit push bekliyor")
        }
        DevEvent::Branch { to, .. } => {
            format!("dal: {}", if to.is_empty() { "?" } else { to })
        }
        DevEvent::Upstream { to, .. } => {
            format!("upstream: {}", if to.is_empty() { "?" } else { to })
        }
        DevEvent::Note { text } => {
            let raw = if text.is_empty() {
                "not"
            } else {
                text.as_str()
            };
            truncate_chars(raw, 60)
        }
    }
}

pub fn apply_reaction_to_pet(pet: &mut Pet, reaction: &Reaction) {
    if pet.sleeping {
        pet.wake();
    }
    pet.play(reaction.clip, true, true);
    if reaction.xp > 0 {
        pet.add_xp(reaction.xp);
    }
    if reaction.coins != 0 {
        pet.add_coins(reaction.coins);
    }
    pet.needs.happiness = (pet.needs.happiness + reaction.happiness as f64).clamp(0.0, 100.0);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastDevEvent {
    pub event: DevEvent,
    pub at_ms: u64,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedReaction {
    pub event: DevEvent,
    pub reaction: Reaction,
    pub line: String,
}

#[derive(Debug, Default)]
pub struct DevLinkQueue {
    queue: VecDeque<DevEvent>,
    next_ready_ms: Option<u64>,
    last_event: Option<LastDevEvent>,
}

impl DevLinkQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn last_event(&self) -> Option<&LastDevEvent> {
        self.last_event.as_ref()
    }

    pub fn enqueue(&mut self, event: DevEvent, enabled: bool) -> bool {
        if !enabled && !matches!(event, DevEvent::Note { .. }) {
            return false;
        }
        if self.queue.len() >= DEV_QUEUE_CAP {
            self.queue.pop_front();
        }
        self.queue.push_back(event);
        true
    }

    pub fn pump(&mut self, now_ms: u64, pet: &mut Pet) -> Option<AppliedReaction> {
        let mut rng = rand::thread_rng();
        self.pump_with_rng(now_ms, pet, &mut rng)
    }

    pub fn pump_with_rng<R: Rng + ?Sized>(
        &mut self,
        now_ms: u64,
        pet: &mut Pet,
        rng: &mut R,
    ) -> Option<AppliedReaction> {
        if self.next_ready_ms.is_some_and(|ready| now_ms < ready) {
            return None;
        }
        let Some(event) = self.queue.pop_front() else {
            self.next_ready_ms = None;
            return None;
        };

        let reaction = reaction_for_with_rng(Some(&event), rng);
        apply_reaction_to_pet(pet, &reaction);
        let line = describe_event(Some(&event));
        self.last_event = Some(LastDevEvent {
            event: event.clone(),
            at_ms: now_ms,
            line: line.clone(),
        });
        self.next_ready_ms = Some(now_ms.saturating_add(DEV_PACE_MS));
        Some(AppliedReaction {
            event,
            reaction,
            line,
        })
    }
}
