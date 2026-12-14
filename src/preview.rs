//! Debug-only offline preview data for visual QA (`FFC_PREVIEW=1`).
//! Never compiled into release builds and never talks to Epic.

use crate::epic_api::{AuthSession, FriendCategory, FriendEntry, FriendsSummary};

const NAMES: &[&str] = &[
    "NightOwl_77",
    "Скорпион",
    "PixelDrifter",
    "xX_Sn1per_Xx",
    "ЛеснойКот",
    "Vortex.TTV",
    "BuilderBob",
    "Зефирка",
    "GhostRecon",
    "CrankKing90",
    "MoonWalker",
    "Тихий_Охотник",
    "BoxFighter",
    "LlamaLord",
    "Сырок",
    "ZeroBuildZen",
    "StormChaser",
    "Dropship",
    "Panda_Pro",
    "ВолкОдиночка",
    "Ninjaa_Clone",
    "TiltedTowers",
    "Sweaty_Sam",
    "Котлетка",
];
const PLATFORMS: &[&str] = &["PSN: ", "XBL: ", "Nintendo: ", "Steam: "];

fn entry(i: usize, category: FriendCategory) -> FriendEntry {
    let base = NAMES[(i * 7) % NAMES.len()];
    let round = i / NAMES.len();
    let display_name = match round {
        0 => base.to_string(),
        1 => format!("{base}_{}", 10 + (i * 37) % 89),
        2 => format!("x{base}"),
        3 => format!("{base}.TV"),
        4 => format!("the{base}"),
        _ => format!("{base}{}", 100 + (i * 53) % 899),
    };
    let external_names = match i % 5 {
        0 | 3 => vec![],
        1 => vec![format!("{}{}", PLATFORMS[0], base.to_lowercase())],
        2 => vec![
            format!("{}{}", PLATFORMS[1], base),
            format!("{}{}", PLATFORMS[3], base.to_lowercase()),
        ],
        _ => vec![format!("{}{}", PLATFORMS[2], base)],
    };
    let year = 2019 + (i * 7) % 8;
    let month = 1 + (i * 5) % 12;
    let day = 1 + (i * 11) % 28;
    FriendEntry {
        account_id: {
            let mut x = (i as u128 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15_f39c_c060_5ced_c835);
            x ^= x >> 61;
            x = x.wrapping_mul(0xd6e8_feb8_6659_fd93_0123_4567_89ab_cdef);
            format!("{:032x}", x ^ (x >> 47))
        },
        category,
        display_name,
        alias: if i % 9 == 4 {
            "duo".into()
        } else {
            String::new()
        },
        note: String::new(),
        favorite: category == FriendCategory::Friend && i % 13 == 2,
        mutual: if i % 4 == 0 { 0 } else { ((i * 3) % 17) as i32 },
        created: format!("{year:04}-{month:02}-{day:02}T12:00:00.000Z"),
        external_names,
    }
}

pub fn session() -> AuthSession {
    AuthSession {
        access_token: String::new(),
        refresh_token: String::new(),
        account_id: "preview".into(),
        display_name: "PreviewPlayer".into(),
        expires_at_unix: f64::MAX,
    }
}

pub fn summary() -> FriendsSummary {
    FriendsSummary {
        friends: (0..140).map(|i| entry(i, FriendCategory::Friend)).collect(),
        incoming: (140..152)
            .map(|i| entry(i, FriendCategory::Incoming))
            .collect(),
        outgoing: (152..190)
            .map(|i| entry(i, FriendCategory::Outgoing))
            .collect(),
        blocklist_count: 3,
    }
}
