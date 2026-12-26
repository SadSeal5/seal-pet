#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealPalette {
    pub highlight: [u8; 3],
    pub belly: [u8; 3],
    pub body: [u8; 3],
    pub spot: [u8; 3],
    pub shadow: [u8; 3],
    pub outline: [u8; 3],
}

/// Source palette present in `assets/seal/*.png`.
pub const SOURCE_PALETTE: SealPalette = SealPalette {
    highlight: [0xf7, 0xfc, 0xff],
    belly: [0xdf, 0xed, 0xf8],
    body: [0xb2, 0xc9, 0xdd],
    spot: [0x98, 0xb0, 0xc6],
    shadow: [0x7e, 0x96, 0xaf],
    outline: [0x1a, 0x22, 0x30],
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SealVariant {
    pub id: &'static str,
    pub name: &'static str,
    pub price: u32,
    pub palette: SealPalette,
}

impl SealVariant {
    pub fn is_classic(&self) -> bool {
        self.id == "classic"
    }

    pub fn remap_rgb(&self, rgb: [u8; 3]) -> [u8; 3] {
        if self.is_classic() {
            return rgb;
        }
        let s = &SOURCE_PALETTE;
        let d = &self.palette;
        if rgb == s.highlight {
            d.highlight
        } else if rgb == s.belly {
            d.belly
        } else if rgb == s.body {
            d.body
        } else if rgb == s.spot {
            d.spot
        } else if rgb == s.shadow {
            d.shadow
        } else if rgb == s.outline {
            d.outline
        } else {
            rgb
        }
    }
}

pub const SEAL_VARIANTS: &[SealVariant] = &[
    SealVariant {
        id: "classic",
        name: "Klasik Buz",
        price: 0,
        palette: SOURCE_PALETTE,
    },
    SealVariant {
        id: "snow",
        name: "Kutup Beyazı",
        price: 25,
        palette: SealPalette {
            highlight: [0xff, 0xff, 0xff],
            belly: [0xf5, 0xf7, 0xff],
            body: [0xdd, 0xe3, 0xf5],
            spot: [0xc1, 0xcb, 0xe4],
            shadow: [0x9e, 0xab, 0xc9],
            outline: [0x24, 0x2b, 0x3d],
        },
    },
    SealVariant {
        id: "cream",
        name: "Vanilya",
        price: 25,
        palette: SealPalette {
            highlight: [0xff, 0xfc, 0xf5],
            belly: [0xf6, 0xec, 0xd8],
            body: [0xdf, 0xc8, 0xa5],
            spot: [0xc9, 0xae, 0x88],
            shadow: [0xaa, 0x8b, 0x64],
            outline: [0x2e, 0x24, 0x1b],
        },
    },
    SealVariant {
        id: "choco",
        name: "Kakao",
        price: 35,
        palette: SealPalette {
            highlight: [0xea, 0xd8, 0xc5],
            belly: [0xd4, 0xb4, 0x96],
            body: [0x8c, 0x5f, 0x42],
            spot: [0x75, 0x4c, 0x33],
            shadow: [0x59, 0x38, 0x24],
            outline: [0x1f, 0x14, 0x0f],
        },
    },
    SealVariant {
        id: "spots",
        name: "Benekli",
        price: 35,
        palette: SealPalette {
            highlight: [0xf4, 0xf7, 0xfa],
            belly: [0xdc, 0xe3, 0xea],
            body: [0x9e, 0xb0, 0xc0],
            spot: [0x4d, 0x5e, 0x70],
            shadow: [0x5a, 0x6c, 0x80],
            outline: [0x18, 0x20, 0x29],
        },
    },
    SealVariant {
        id: "pink",
        name: "Şeker Pembe",
        price: 45,
        palette: SealPalette {
            highlight: [0xff, 0xf5, 0xf9],
            belly: [0xff, 0xdb, 0xe8],
            body: [0xf7, 0xa8, 0xc4],
            spot: [0xe8, 0x8c, 0xaf],
            shadow: [0xcf, 0x6e, 0x93],
            outline: [0x36, 0x1a, 0x26],
        },
    },
    SealVariant {
        id: "mint",
        name: "Nane Yeşili",
        price: 45,
        palette: SealPalette {
            highlight: [0xf2, 0xff, 0xfb],
            belly: [0xce, 0xf7, 0xea],
            body: [0x8c, 0xdc, 0xc5],
            spot: [0x6e, 0xc2, 0xab],
            shadow: [0x51, 0xa2, 0x8d],
            outline: [0x15, 0x2b, 0x26],
        },
    },
    SealVariant {
        id: "lavender",
        name: "Lavanta",
        price: 55,
        palette: SealPalette {
            highlight: [0xfa, 0xf5, 0xff],
            belly: [0xe9, 0xd5, 0xff],
            body: [0xc4, 0xa3, 0xf5],
            spot: [0xaa, 0x84, 0xe0],
            shadow: [0x89, 0x63, 0xc2],
            outline: [0x22, 0x17, 0x36],
        },
    },
    SealVariant {
        id: "midnight",
        name: "Gece Yarısı",
        price: 65,
        palette: SealPalette {
            highlight: [0xdc, 0xe6, 0xf7],
            belly: [0x8b, 0xa0, 0xc4],
            body: [0x3d, 0x4f, 0x73],
            spot: [0x2f, 0x3f, 0x5e],
            shadow: [0x22, 0x2f, 0x4a],
            outline: [0x0d, 0x12, 0x1d],
        },
    },
    SealVariant {
        id: "golden",
        name: "Altın Fok",
        price: 90,
        palette: SealPalette {
            highlight: [0xff, 0xfb, 0xeb],
            belly: [0xfe, 0xf0, 0x8a],
            body: [0xf5, 0xb8, 0x33],
            spot: [0xdf, 0xa0, 0x20],
            shadow: [0xb8, 0x7a, 0x14],
            outline: [0x2e, 0x1f, 0x09],
        },
    },
];

pub fn find_variant(id: &str) -> Option<&'static SealVariant> {
    SEAL_VARIANTS.iter().find(|v| v.id == id)
}

pub fn variant_or_classic(id: &str) -> &'static SealVariant {
    find_variant(id).unwrap_or(&SEAL_VARIANTS[0])
}
