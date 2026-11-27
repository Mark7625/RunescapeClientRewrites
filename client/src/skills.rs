pub const SKILLS_COUNT: usize = 25;

pub const SKILL_NAMES: [&str; 25] = [
    "attack",
    "defence",
    "strength",
    "hitpoints",
    "ranged",
    "prayer",
    "magic",
    "cooking",
    "woodcutting",
    "fletching",
    "fishing",
    "firemaking",
    "crafting",
    "smithing",
    "mining",
    "herblore",
    "agility",
    "thieving",
    "slayer",
    "farming",
    "runecraft",
    "-unused-",
    "-unused-",
    "-unused-",
    "-unused-",
];

pub const SKILL_ENABLED: [bool; 25] = [
    true, true, true, true, true, true, true, true, true, true, true, true, true, true, true, true,
    true, true, true, false, true, false, false, false, false,
];

// Port of Client's EXPERIENCE_TABLE static initialiser - cumulative XP required to reach level
// n+1, divided by 4. Shared by World::update_skill (recomputing skillMaxLevel) and
// GameScreen::parse_interface_opcode (opcode 6's "experience for this skill's virtual max level"
// lookup).
pub fn experience_table() -> [i32; 99] {
    let mut table = [0i32; 99];
    let mut total_exp = 0i32;
    for (n, entry) in table.iter_mut().enumerate() {
        let level = (n + 1) as f64;
        let exp = (level + 300.0 * 2f64.powf(level / 7.0)) as i32;
        total_exp += exp;
        *entry = total_exp / 4;
    }
    table
}
