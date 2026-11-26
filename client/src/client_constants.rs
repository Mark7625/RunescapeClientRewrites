// A handful of small constant tables that live as `static`/`final` fields directly on
// Client.java (10631 lines, out of scope - see AGENTS.md/README). Client.java itself isn't
// ported, but several under-900-line classes (Player, NPC, GameObject, EntityDefinition,
// GameObjectDefinition) need these exact values to port their own methods faithfully, so they're
// pulled out here rather than left as magic numbers or dead/missing lookups.

// Per-body-part recolour palettes used by character appearance model building (indices 0-4:
// hair, torso, legs, feet, skin).
pub const APPEARANCE_COLOURS: [&[i32]; 5] = [
    &[
        6798, 107, 10283, 16, 4797, 7744, 5799, 4634, 33697, 22433, 2983, 54193,
    ],
    &[
        8741, 12, 64030, 43162, 7735, 8404, 1701, 38430, 24094, 10153, 56621, 4783, 1341, 16578,
        35003, 25239,
    ],
    &[
        25238, 8742, 12, 64030, 43162, 7735, 8404, 1701, 38430, 24094, 10153, 56621, 4783, 1341,
        16578, 35003,
    ],
    &[4626, 11146, 6439, 12, 4758, 10270],
    &[4550, 4537, 5681, 5673, 5790, 6806, 8076, 4574],
];

pub const BEARD_COLOURS: [i32; 16] = [
    9104, 10275, 7595, 3610, 7975, 8526, 918, 38802, 24466, 10145, 58654, 5027, 1457, 16565, 34991,
    25486,
];

// Client.java computes this once in its constructor as `2^(bit+1) - 1` for bit in 0..32 (int
// overflow wraps bit 31 to -1, i.e. all bits set) - ported as a function rather than a literal
// table since it's pure arithmetic.
pub fn bitfield_max_value(bit: i32) -> i32 {
    let mut total_exp: i32 = 2;
    for _ in 0..bit {
        total_exp = total_exp.wrapping_mul(2);
    }
    total_exp.wrapping_sub(1)
}
