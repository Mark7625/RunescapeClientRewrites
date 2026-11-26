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
