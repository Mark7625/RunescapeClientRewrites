use std::fs::File;
use std::fs::OpenOptions;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flate2::read::GzDecoder;

use crate::animation::AnimationTable;
use crate::audio::EffectTable;
use crate::bench::BootTimer;
use crate::cache::{Archive, FileCache};
use crate::censor::CensorData;
use crate::definition::{
    AnimationSequence, EntityDefinitionIndex, FloorDefinition, GameObjectDefinitionIndex,
    IdentityKit, ItemDefinitionIndex, SpotAnimation, VarBit, Varp,
};
use crate::gfx::{DrawingArea, GameFont, IndexedImage, Minimap, Sprite};
use crate::ondemand::OnDemandFetcher;
use crate::rasterizer::Rasterizer;
use crate::rs_interface::{self, RSInterface};
use crate::scene::{CollisionMap, WorldController};
use crate::screen::{TitleScreen, loading_screen};

pub struct GameAssets {
    pub world_controller: WorldController,
    pub collision_maps: Vec<CollisionMap>,
    pub on_demand: Arc<Mutex<OnDemandFetcher>>,

    pub var_bits: Vec<VarBit>,
    pub varps: Vec<Varp>,
    pub spot_animations: Vec<SpotAnimation>,
    pub identity_kits: Vec<IdentityKit>,
    pub animation_sequences: Vec<AnimationSequence>,
    pub floor_definitions: Vec<FloorDefinition>,
    pub game_object_definition_index: GameObjectDefinitionIndex,
    pub item_definition_index: ItemDefinitionIndex,
    pub entity_definition_index: EntityDefinitionIndex,

    pub rasterizer: Rasterizer,
    pub effect_table: EffectTable,
    pub censor_data: CensorData,
    pub rs_interfaces: Vec<RSInterface>,

    pub inventory_background_image: IndexedImage,
    pub chat_background_image: IndexedImage,
    pub minimap: Minimap,
    pub back_base_1_image: IndexedImage,
    pub back_base_2_image: IndexedImage,
    pub back_hmid_1_image: IndexedImage,
    pub side_icon_image: Vec<IndexedImage>,
    pub hit_mark_image: Vec<Option<Sprite>>,
    pub head_icons: Vec<Option<Sprite>>,
    pub crosses: Vec<Sprite>,
    pub scroll_bar_up: IndexedImage,
    pub scroll_bar_down: IndexedImage,
    pub red_stone_1: IndexedImage,
    pub red_stone_2: IndexedImage,
    pub red_stone_3: IndexedImage,
    pub red_stone_1_2: IndexedImage,
    pub red_stone_2_2: IndexedImage,
    pub red_stone_1_3: IndexedImage,
    pub red_stone_2_3: IndexedImage,
    pub red_stone_3_2: IndexedImage,
    pub red_stone_1_4: IndexedImage,
    pub red_stone_2_4: IndexedImage,
    pub mod_icons: Vec<IndexedImage>,

    pub back_left_ip1: DrawingArea,
    pub back_left_ip2: DrawingArea,
    pub back_right_ip1: DrawingArea,
    pub back_right_ip2: DrawingArea,
    pub back_top_ip1: DrawingArea,
    pub back_vmid_ip1: DrawingArea,
    pub back_vmid_ip2: DrawingArea,
    pub back_vmid_ip3: DrawingArea,
    pub back_vmid_ip2_2: DrawingArea,

    // Animations/maps/midi below are only counted, not kept; models go through model.rs instead.
    pub models_fetched: i32,
    pub models_requested: i32,
    pub animations_fetched: i32,
    pub animations_requested: i32,
    pub maps_fetched: i32,
    pub maps_requested: i32,
    pub midi_fetched: bool,
    pub uid: i32,
}

fn get_uid(cache_dir: &Path) -> i32 {
    use std::io::Write as _;

    let uid_path = cache_dir.join("uid.dat");
    if !uid_path.exists() || std::fs::metadata(&uid_path).map(|m| m.len()).unwrap_or(0) < 4 {
        if let Ok(mut file) = File::create(&uid_path) {
            let value = (crate::rand_util::rand_f64() * 99999999.0) as i32;
            let _ = file.write_all(&value.to_be_bytes());
        }
    }
    let Ok(mut file) = File::open(&uid_path) else {
        return 0;
    };
    let mut bytes = [0u8; 4];
    if file.read_exact(&mut bytes).is_err() {
        return 0;
    }
    i32::from_be_bytes(bytes).wrapping_add(1)
}

fn open_cache(cache_dir: &Path, idx_name: &str, store_id: i32) -> FileCache {
    let dat_path = cache_dir.join("main_file_cache.dat");
    let idx_path = cache_dir.join(idx_name);

    let data_file: File = OpenOptions::new()
        .read(true)
        .open(&dat_path)
        .unwrap_or_else(|e| panic!("failed to open {}: {}", dat_path.display(), e));
    let index_file: File = OpenOptions::new()
        .read(true)
        .open(&idx_path)
        .unwrap_or_else(|e| panic!("failed to open {}: {}", idx_path.display(), e));

    FileCache::new(data_file, index_file, store_id)
}

fn load_archive(cache: &mut FileCache, index: i32, name: &str) -> Archive {
    let data = cache
        .decompress(index)
        .unwrap_or_else(|| panic!("failed to decompress archive {index} ({name})"));
    Archive::new(data)
}

// On-demand file types are gzip-compressed on top of FileCache's sector-chain layer.
fn gunzip(data: &[u8]) -> Option<Vec<u8>> {
    let mut output = Vec::new();
    GzDecoder::new(data).read_to_end(&mut output).ok()?;
    Some(output)
}

fn rsimage_producer(sprite: &Sprite) -> DrawingArea {
    let mut drawing_area = DrawingArea::new(sprite.width, sprite.height);
    sprite.draw_inverse(&mut drawing_area, 0, 0);
    drawing_area
}

enum Stage {
    Start,
    LoadConfig,
    LoadInterface,
    LoadMedia,
    LoadTextures,
    LoadWordenc,
    LoadSounds,
    AllocateSceneArrays,
    UnpackMedia,
    LoadVersionList,
    FetchModels,
    FetchAnimations,
    FetchMaps,
    FetchMidi,
    Done,
}

pub struct BootSequence {
    cache_dir: PathBuf,
    stage: Stage,
    timer: BootTimer,
    low_memory: bool,
    host: String,
    on_demand_enabled: bool,
    scene_size: i32,

    font_bold: Option<GameFont>,
    title_screen: Option<TitleScreen>,
    archive_interface: Option<Archive>,
    archive_media: Option<Archive>,
    archive_textures: Option<Archive>,
    archive_wordenc: Option<Archive>,
    archive_sounds: Option<Archive>,
    archive_versions: Option<Archive>,
    on_demand: Option<Arc<Mutex<OnDemandFetcher>>>,

    world_controller: Option<WorldController>,
    collision_maps: Vec<CollisionMap>,

    var_bits: Vec<VarBit>,
    varps: Vec<Varp>,
    spot_animations: Vec<SpotAnimation>,
    identity_kits: Vec<IdentityKit>,
    animation_sequences: Vec<AnimationSequence>,
    floor_definitions: Vec<FloorDefinition>,
    game_object_definition_index: Option<GameObjectDefinitionIndex>,
    item_definition_index: Option<ItemDefinitionIndex>,
    entity_definition_index: Option<EntityDefinitionIndex>,

    rasterizer: Option<Rasterizer>,
    effect_table: Option<EffectTable>,
    censor_data: Option<CensorData>,

    assets: Option<GameAssets>,
}

pub enum StepOutcome {
    InProgress { percent: i32, label: String },
    Done,
}

impl BootSequence {
    pub fn new(
        cache_dir: &Path,
        bench_enabled: bool,
        low_memory: bool,
        host: &str,
        on_demand_enabled: bool,
        scene_size: i32,
    ) -> Self {
        let mut timer = BootTimer::new(bench_enabled);
        timer.record(0, "Loading...");

        let mut cache = open_cache(cache_dir, "main_file_cache.idx0", 1);

        let archive_title = load_archive(&mut cache, 1, "title");
        timer.record(5, "Title archive loaded");

        let font_small = GameFont::new("p11_full", &archive_title, false);
        let font_bold = GameFont::new("b12_full", &archive_title, false);
        timer.record(8, "Fonts loaded");

        let title_screen = TitleScreen::new(&archive_title, font_small, font_bold);
        timer.record(12, "Title screen sprites loaded");

        // font_bold was moved into TitleScreen; load a second instance for the loading bar.
        let font_bold = GameFont::new("b12_full", &archive_title, false);

        BootSequence {
            cache_dir: cache_dir.to_path_buf(),
            stage: Stage::Start,
            timer,
            low_memory,
            host: host.to_string(),
            on_demand_enabled,
            scene_size,
            font_bold: Some(font_bold),
            title_screen: Some(title_screen),
            archive_interface: None,
            archive_media: None,
            archive_textures: None,
            archive_wordenc: None,
            archive_sounds: None,
            archive_versions: None,
            on_demand: None,
            world_controller: None,
            collision_maps: Vec::new(),
            var_bits: Vec::new(),
            varps: Vec::new(),
            spot_animations: Vec::new(),
            identity_kits: Vec::new(),
            animation_sequences: Vec::new(),
            floor_definitions: Vec::new(),
            game_object_definition_index: None,
            item_definition_index: None,
            entity_definition_index: None,
            rasterizer: None,
            effect_table: None,
            censor_data: None,
            assets: None,
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self.stage, Stage::Done)
    }

    pub fn draw_progress(&mut self, drawing_area: &mut DrawingArea, percent: i32, label: &str) {
        if let Some(font_bold) = &mut self.font_bold {
            loading_screen::draw(drawing_area, font_bold, percent, label);
        }
    }

    pub fn step(&mut self) -> StepOutcome {
        match self.stage {
            Stage::Start => {
                // Independent idx0 entries, so decompress them in parallel instead of in stages.
                let cache_dir = &self.cache_dir;
                let (
                    archive_config,
                    archive_interface,
                    archive_media,
                    archive_textures,
                    archive_wordenc,
                    archive_sounds,
                    archive_versions,
                ) = std::thread::scope(|scope| {
                    let h_config = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            2,
                            "config",
                        )
                    });
                    let h_interface = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            3,
                            "interface",
                        )
                    });
                    let h_media = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            4,
                            "media",
                        )
                    });
                    let h_versions = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            5,
                            "versionlist",
                        )
                    });
                    let h_textures = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            6,
                            "textures",
                        )
                    });
                    let h_wordenc = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            7,
                            "wordenc",
                        )
                    });
                    let h_sounds = scope.spawn(|| {
                        load_archive(
                            &mut open_cache(cache_dir, "main_file_cache.idx0", 1),
                            8,
                            "sounds",
                        )
                    });
                    (
                        h_config.join().unwrap(),
                        h_interface.join().unwrap(),
                        h_media.join().unwrap(),
                        h_textures.join().unwrap(),
                        h_wordenc.join().unwrap(),
                        h_sounds.join().unwrap(),
                        h_versions.join().unwrap(),
                    )
                });
                self.timer.record(15, "Config archive loaded");

                // Independent config archive entries, so load them in parallel.
                let archive_config_ref = &archive_config;
                let low_memory = self.low_memory;
                std::thread::scope(|scope| {
                    let h_anim =
                        scope.spawn(|| AnimationSequence::unpack_config(archive_config_ref));
                    let h_object = scope
                        .spawn(move || GameObjectDefinitionIndex::load(archive_config_ref, low_memory));
                    let h_floor = scope.spawn(|| FloorDefinition::load(archive_config_ref));
                    let h_item = scope.spawn(|| ItemDefinitionIndex::load(archive_config_ref));
                    let h_entity = scope.spawn(|| EntityDefinitionIndex::load(archive_config_ref));
                    let h_kit = scope.spawn(|| IdentityKit::load(archive_config_ref));
                    let h_spot = scope.spawn(|| SpotAnimation::load(archive_config_ref));
                    let h_varp = scope.spawn(|| Varp::load(archive_config_ref));
                    let h_varbit = scope.spawn(|| VarBit::load(archive_config_ref));

                    self.animation_sequences = h_anim.join().unwrap();
                    self.game_object_definition_index = Some(h_object.join().unwrap());
                    self.floor_definitions = h_floor.join().unwrap();
                    self.item_definition_index = Some(h_item.join().unwrap());
                    self.entity_definition_index = Some(h_entity.join().unwrap());
                    self.identity_kits = h_kit.join().unwrap();
                    self.spot_animations = h_spot.join().unwrap();
                    self.varps = h_varp.join().unwrap();
                    self.var_bits = h_varbit.join().unwrap();
                });
                self.timer.record(20, "Config unpacked");

                self.archive_interface = Some(archive_interface);
                self.archive_media = Some(archive_media);
                self.archive_textures = Some(archive_textures);
                self.archive_wordenc = Some(archive_wordenc);
                self.archive_sounds = Some(archive_sounds);
                self.archive_versions = Some(archive_versions);

                self.stage = Stage::LoadConfig;
                StepOutcome::InProgress {
                    percent: 20,
                    label: "Unpacking config".into(),
                }
            }
            Stage::LoadConfig => {
                self.timer.record(25, "Interface archive loaded");
                self.stage = Stage::LoadInterface;
                StepOutcome::InProgress {
                    percent: 25,
                    label: "Unpacking interfaces".into(),
                }
            }
            Stage::LoadInterface => {
                self.timer.record(30, "Media archive loaded");
                self.stage = Stage::LoadMedia;
                StepOutcome::InProgress {
                    percent: 30,
                    label: "Requesting 2d graphics".into(),
                }
            }
            Stage::LoadMedia => {
                let archive_textures = self
                    .archive_textures
                    .take()
                    .expect("textures archive missing");
                self.timer.record(35, "Textures archive loaded");

                let mut rasterizer = Rasterizer::new(self.low_memory);
                rasterizer.unpack_textures(&archive_textures);
                rasterizer.calculate_palette(0.8);
                rasterizer.reset_textures();
                self.rasterizer = Some(rasterizer);
                self.timer.record(40, "Textures unpacked");

                self.stage = Stage::LoadTextures;
                StepOutcome::InProgress {
                    percent: 40,
                    label: "Unpacking textures".into(),
                }
            }
            Stage::LoadTextures => {
                let archive_wordenc = self
                    .archive_wordenc
                    .take()
                    .expect("wordenc archive missing");
                self.timer.record(45, "Wordenc archive loaded");
                self.censor_data = Some(CensorData::load(&archive_wordenc));
                self.timer.record(47, "Word filter unpacked");
                self.stage = Stage::LoadWordenc;
                StepOutcome::InProgress {
                    percent: 47,
                    label: "Requesting chat system".into(),
                }
            }
            Stage::LoadWordenc => {
                let archive_sounds = self.archive_sounds.take().expect("sounds archive missing");
                let sounds_data = archive_sounds.decompress_file("sounds.dat").unwrap();
                self.timer.record(50, "Sounds archive loaded");
                self.effect_table = Some(EffectTable::load(&sounds_data));
                self.timer.record(53, "Sound effects unpacked");
                self.stage = Stage::LoadSounds;
                StepOutcome::InProgress {
                    percent: 53,
                    label: "Unpacking sounds".into(),
                }
            }
            Stage::LoadSounds => {
                let scene_size = self.scene_size;
                self.world_controller = Some(WorldController::new(scene_size, scene_size));
                self.collision_maps = (0..4)
                    .map(|_| CollisionMap::new(scene_size, scene_size))
                    .collect();
                self.timer.record(56, "Scene arrays allocated");
                self.stage = Stage::AllocateSceneArrays;
                StepOutcome::InProgress {
                    percent: 56,
                    label: "Preparing game engine".into(),
                }
            }
            Stage::AllocateSceneArrays => {
                let archive_media = self.archive_media.as_ref().expect("media archive missing");
                let archive_interface = self
                    .archive_interface
                    .as_ref()
                    .expect("interface archive missing");

                // Disjoint media archive reads plus an independent interface unpack, run in parallel.
                #[allow(clippy::type_complexity)]
                let (group_a, group_b, group_c, group_d, group_e, group_f, rs_interfaces) =
                    crate::util::with_silent_panics(|| {
                        std::thread::scope(|scope| {
                            let h_a = scope.spawn(|| {
                                let inventory_background_image =
                                    IndexedImage::new(archive_media, "invback", 0);
                                let chat_background_image =
                                    IndexedImage::new(archive_media, "chatback", 0);
                                let minimap = Minimap::load(archive_media);
                                (inventory_background_image, chat_background_image, minimap)
                            });
                            let h_b = scope.spawn(|| {
                                let back_base_1_image =
                                    IndexedImage::new(archive_media, "backbase1", 0);
                                let back_base_2_image =
                                    IndexedImage::new(archive_media, "backbase2", 0);
                                let back_hmid_1_image =
                                    IndexedImage::new(archive_media, "backhmid1", 0);
                                let side_icon_image = (0..13)
                                    .map(|i| IndexedImage::new(archive_media, "sideicons", i))
                                    .collect();
                                (
                                    back_base_1_image,
                                    back_base_2_image,
                                    back_hmid_1_image,
                                    side_icon_image,
                                )
                            });
                            let h_c = scope.spawn(|| {
                                let hit_mark_image =
                                    crate::util::parallel_load_until_failure(20, |i| {
                                        Sprite::from_archive(archive_media, "hitmarks", i)
                                    });
                                let head_icons =
                                    crate::util::parallel_load_until_failure(20, |i| {
                                        Sprite::from_archive(archive_media, "headicons", i)
                                    });
                                (hit_mark_image, head_icons)
                            });
                            let h_d = scope.spawn(|| {
                                let crosses = (0..8)
                                    .map(|i| Sprite::from_archive(archive_media, "cross", i))
                                    .collect();
                                let scroll_bar_up =
                                    IndexedImage::new(archive_media, "scrollbar", 0);
                                let scroll_bar_down =
                                    IndexedImage::new(archive_media, "scrollbar", 1);
                                (crosses, scroll_bar_up, scroll_bar_down)
                            });
                            let h_e = scope.spawn(|| {
                                let red_stone_1 = IndexedImage::new(archive_media, "redstone1", 0);
                                let red_stone_2 = IndexedImage::new(archive_media, "redstone2", 0);
                                let red_stone_3 = IndexedImage::new(archive_media, "redstone3", 0);
                                let mut red_stone_1_2 = red_stone_1.clone();
                                red_stone_1_2.flip_horizontally();
                                let mut red_stone_2_2 = red_stone_2.clone();
                                red_stone_2_2.flip_horizontally();
                                let mut red_stone_1_3 = red_stone_1.clone();
                                red_stone_1_3.flip_vertically();
                                let mut red_stone_2_3 = red_stone_2.clone();
                                red_stone_2_3.flip_vertically();
                                let mut red_stone_3_2 = red_stone_3.clone();
                                red_stone_3_2.flip_vertically();
                                let mut red_stone_1_4 = red_stone_1_2.clone();
                                red_stone_1_4.flip_vertically();
                                let mut red_stone_2_4 = red_stone_2_2.clone();
                                red_stone_2_4.flip_vertically();
                                let mod_icons = (0..2)
                                    .map(|i| IndexedImage::new(archive_media, "mod_icons", i))
                                    .collect();
                                (
                                    red_stone_1,
                                    red_stone_2,
                                    red_stone_3,
                                    red_stone_1_2,
                                    red_stone_2_2,
                                    red_stone_1_3,
                                    red_stone_2_3,
                                    red_stone_3_2,
                                    red_stone_1_4,
                                    red_stone_2_4,
                                    mod_icons,
                                )
                            });
                            let h_f = scope.spawn(|| {
                                let back_left_ip1 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backleft1",
                                    0,
                                ));
                                let back_left_ip2 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backleft2",
                                    0,
                                ));
                                let back_right_ip1 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backright1",
                                    0,
                                ));
                                let back_right_ip2 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backright2",
                                    0,
                                ));
                                let back_top_ip1 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backtop1",
                                    0,
                                ));
                                let back_vmid_ip1 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backvmid1",
                                    0,
                                ));
                                let back_vmid_ip2 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backvmid2",
                                    0,
                                ));
                                let back_vmid_ip3 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backvmid3",
                                    0,
                                ));
                                let back_vmid_ip2_2 = rsimage_producer(&Sprite::from_archive(
                                    archive_media,
                                    "backhmid2",
                                    0,
                                ));
                                (
                                    back_left_ip1,
                                    back_left_ip2,
                                    back_right_ip1,
                                    back_right_ip2,
                                    back_top_ip1,
                                    back_vmid_ip1,
                                    back_vmid_ip2,
                                    back_vmid_ip3,
                                    back_vmid_ip2_2,
                                )
                            });
                            let h_interfaces = scope.spawn(|| {
                                rs_interface::unpack(archive_interface, Some(archive_media))
                            });

                            (
                                h_a.join().unwrap(),
                                h_b.join().unwrap(),
                                h_c.join().unwrap(),
                                h_d.join().unwrap(),
                                h_e.join().unwrap(),
                                h_f.join().unwrap(),
                                h_interfaces.join().unwrap(),
                            )
                        })
                    });

                let (inventory_background_image, chat_background_image, minimap) = group_a;
                let (back_base_1_image, back_base_2_image, back_hmid_1_image, side_icon_image) =
                    group_b;
                let (hit_mark_image, head_icons) = group_c;
                let (crosses, scroll_bar_up, scroll_bar_down) = group_d;
                let (
                    red_stone_1,
                    red_stone_2,
                    red_stone_3,
                    red_stone_1_2,
                    red_stone_2_2,
                    red_stone_1_3,
                    red_stone_2_3,
                    red_stone_3_2,
                    red_stone_1_4,
                    red_stone_2_4,
                    mod_icons,
                ) = group_e;
                let (
                    back_left_ip1,
                    back_left_ip2,
                    back_right_ip1,
                    back_right_ip2,
                    back_top_ip1,
                    back_vmid_ip1,
                    back_vmid_ip2,
                    back_vmid_ip3,
                    back_vmid_ip2_2,
                ) = group_f;

                self.timer
                    .record(80, "Media and interfaces unpacked (parallel)");

                self.archive_media = None;
                self.archive_interface = None;

                self.assets = Some(GameAssets {
                    world_controller: self.world_controller.take().unwrap(),
                    collision_maps: std::mem::take(&mut self.collision_maps),
                    // Placeholder; Stage::FetchMaps replaces this once the real one is ready.
                    on_demand: Arc::new(Mutex::new(OnDemandFetcher::empty())),
                    var_bits: std::mem::take(&mut self.var_bits),
                    varps: std::mem::take(&mut self.varps),
                    spot_animations: std::mem::take(&mut self.spot_animations),
                    identity_kits: std::mem::take(&mut self.identity_kits),
                    animation_sequences: std::mem::take(&mut self.animation_sequences),
                    floor_definitions: std::mem::take(&mut self.floor_definitions),
                    game_object_definition_index: self.game_object_definition_index.take().unwrap(),
                    item_definition_index: self.item_definition_index.take().unwrap(),
                    entity_definition_index: self.entity_definition_index.take().unwrap(),
                    rasterizer: self.rasterizer.take().unwrap(),
                    effect_table: self.effect_table.take().unwrap(),
                    censor_data: self.censor_data.take().unwrap(),
                    rs_interfaces,
                    inventory_background_image,
                    chat_background_image,
                    minimap,
                    back_base_1_image,
                    back_base_2_image,
                    back_hmid_1_image,
                    side_icon_image,
                    hit_mark_image,
                    head_icons,
                    crosses,
                    scroll_bar_up,
                    scroll_bar_down,
                    red_stone_1,
                    red_stone_2,
                    red_stone_3,
                    red_stone_1_2,
                    red_stone_2_2,
                    red_stone_1_3,
                    red_stone_2_3,
                    red_stone_3_2,
                    red_stone_1_4,
                    red_stone_2_4,
                    mod_icons,
                    back_left_ip1,
                    back_left_ip2,
                    back_right_ip1,
                    back_right_ip2,
                    back_top_ip1,
                    back_vmid_ip1,
                    back_vmid_ip2,
                    back_vmid_ip3,
                    back_vmid_ip2_2,
                    models_fetched: 0,
                    models_requested: 0,
                    animations_fetched: 0,
                    animations_requested: 0,
                    maps_fetched: 0,
                    maps_requested: 0,
                    midi_fetched: false,
                    uid: get_uid(&self.cache_dir),
                });

                self.stage = Stage::UnpackMedia;
                StepOutcome::InProgress {
                    percent: 80,
                    label: "Connecting to update server".into(),
                }
            }
            Stage::UnpackMedia => {
                let archive_versions = self
                    .archive_versions
                    .take()
                    .expect("versionlist archive missing");
                let on_demand = Arc::new(Mutex::new(OnDemandFetcher::start(
                    &archive_versions,
                    &self.host,
                )));
                // With on-demand disabled, `crate::ondemand::global()` stays unset and fetch-on-miss
                // call sites fall back to local-cache-only behavior.
                if self.on_demand_enabled {
                    crate::ondemand::set_global(on_demand.clone());
                    crate::ondemand::spawn(on_demand.clone());
                }
                self.timer.record(83, "Versionlist parsed");
                self.on_demand = Some(on_demand);
                self.stage = Stage::LoadVersionList;
                StepOutcome::InProgress {
                    percent: 83,
                    label: "Requesting animations".into(),
                }
            }
            Stage::LoadVersionList => {
                let on_demand = self.on_demand.as_ref().unwrap().clone();
                let model_count = on_demand.lock().unwrap().model_count();
                let cache_dir = &self.cache_dir;

                crate::model::init(cache_dir, model_count);

                let workers = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
                    .max(1)
                    .min(model_count.max(1));
                let chunk_size = model_count.div_ceil(workers.max(1)).max(1);
                let (requested, fetched): (i32, i32) = std::thread::scope(|scope| {
                    (0..model_count)
                        .step_by(chunk_size)
                        .map(|start| {
                            let end = (start + chunk_size).min(model_count);
                            let on_demand = on_demand.clone();
                            scope.spawn(move || {
                                let mut model_cache =
                                    open_cache(cache_dir, "main_file_cache.idx1", 2);
                                let mut requested = 0;
                                let mut fetched = 0;
                                for i in start..end {
                                    if (on_demand.lock().unwrap().get_model_id(i) & 1) != 0 {
                                        requested += 1;
                                        if model_cache.decompress(i as i32).is_some() {
                                            fetched += 1;
                                        } else {
                                            on_demand
                                                .lock()
                                                .unwrap()
                                                .request_with_type(0, i as i32);
                                        }
                                    }
                                }
                                (requested, fetched)
                            })
                        })
                        .collect::<Vec<_>>()
                        .into_iter()
                        .map(|handle| handle.join().unwrap())
                        .fold((0, 0), |(rt, ft), (r, f)| (rt + r, ft + f))
                });
                self.timer.record(88, "Models fetched");
                if let Some(assets) = &mut self.assets {
                    assets.models_requested = requested;
                    assets.models_fetched = fetched;
                }
                self.stage = Stage::FetchModels;
                StepOutcome::InProgress {
                    percent: 88,
                    label: "Requesting models".into(),
                }
            }
            Stage::FetchModels => {
                let on_demand = self.on_demand.as_ref().unwrap().clone();
                let anim_count = on_demand.lock().unwrap().get_anim_count();
                let cache_dir = &self.cache_dir;

                // Fetch is split across threads; decode happens after rejoining since
                // AnimationTable::decode shares tables across entries and can't run in parallel.
                let workers = std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(4)
                    .max(1)
                    .min(anim_count.max(1));
                let chunk_size = anim_count.div_ceil(workers.max(1)).max(1);
                let fetched_data: Vec<(usize, Vec<u8>)> = std::thread::scope(|scope| {
                    (0..anim_count)
                        .step_by(chunk_size)
                        .map(|start| {
                            let end = (start + chunk_size).min(anim_count);
                            scope.spawn(move || {
                                let mut anim_cache =
                                    open_cache(cache_dir, "main_file_cache.idx2", 3);
                                (start..end)
                                    .filter_map(|i| {
                                        if let Some(data) = anim_cache
                                            .decompress(i as i32)
                                            .and_then(|raw| gunzip(&raw))
                                        {
                                            return Some((i, data));
                                        }
                                        let data = crate::ondemand::fetch_blocking(
                                            1,
                                            i as i32,
                                            std::time::Duration::from_secs(3),
                                        )?;
                                        Some((i, data))
                                    })
                                    .collect::<Vec<_>>()
                            })
                        })
                        .collect::<Vec<_>>()
                        .into_iter()
                        .flat_map(|handle| handle.join().unwrap())
                        .collect()
                });

                let mut animation_table = AnimationTable::init(anim_count);
                for (_, data) in &fetched_data {
                    animation_table.decode(data);
                }
                let fetched = fetched_data.len() as i32;
                crate::model::init_animations(animation_table);

                self.timer.record(92, "Animations fetched");
                if let Some(assets) = &mut self.assets {
                    assets.animations_requested = anim_count as i32;
                    assets.animations_fetched = fetched;
                }
                self.stage = Stage::FetchAnimations;
                StepOutcome::InProgress {
                    percent: 92,
                    label: "Requesting maps".into(),
                }
            }
            Stage::FetchAnimations => {
                let on_demand = self.on_demand.as_ref().unwrap();
                let coords = [(47, 48), (48, 48), (49, 48), (47, 47), (48, 47), (48, 148)];
                let mut map_cache = open_cache(&self.cache_dir, "main_file_cache.idx4", 5);
                let mut requested = 0;
                let mut fetched = 0;
                for (x, y) in coords {
                    for map_type in 0..2 {
                        let id = on_demand.lock().unwrap().get_map_id(map_type, x, y);
                        if id >= 0 {
                            requested += 1;
                            if map_cache.decompress(id).is_some() {
                                fetched += 1;
                            } else {
                                on_demand.lock().unwrap().request_with_type(3, id);
                            }
                        }
                    }
                }
                self.timer.record(96, "Maps fetched");
                if let Some(assets) = &mut self.assets {
                    assets.maps_requested = requested;
                    assets.maps_fetched = fetched;
                }
                self.stage = Stage::FetchMaps;
                StepOutcome::InProgress {
                    percent: 96,
                    label: "Starting game".into(),
                }
            }
            Stage::FetchMaps => {
                let mut midi_cache = open_cache(&self.cache_dir, "main_file_cache.idx3", 4);
                let fetched = midi_cache.decompress(0).is_some();
                self.timer.record(100, "Midi fetched");
                if let Some(assets) = &mut self.assets {
                    assets.midi_fetched = fetched;
                    assets.on_demand = self.on_demand.take().unwrap();
                }
                self.stage = Stage::FetchMidi;
                StepOutcome::InProgress {
                    percent: 100,
                    label: "Starting game".into(),
                }
            }
            Stage::FetchMidi => {
                self.stage = Stage::Done;
                StepOutcome::Done
            }
            Stage::Done => StepOutcome::Done,
        }
    }

    pub fn finish(mut self) -> (TitleScreen, GameAssets) {
        self.timer.record(100, "Login screen shown");
        self.timer.write_csv();
        (
            self.title_screen.take().unwrap(),
            self.assets.take().unwrap(),
        )
    }
}

#[cfg(test)]
mod effect_synthesis_test {
    use super::*;

    #[test]
    #[ignore]
    fn every_effect_encodes_without_panicking() {
        let mut boot = BootSequence::new(std::path::Path::new("cache"), false, false, "127.0.0.1", false, crate::config::BASE_SCENE_SIZE);
        loop {
            if let StepOutcome::Done = boot.step() {
                break;
            }
        }
        let (_title_screen, mut assets) = boot.finish();

        let mut encoded_count = 0;
        for id in 0..assets.effect_table.effects.len() {
            if assets.effect_table.effects[id].is_some() {
                let data = assets.effect_table.data(1, id);
                assert!(data.is_some(), "effect {id} failed to encode");
                encoded_count += 1;
            }
        }
        println!("encoded {encoded_count} effects without panicking");
        assert!(
            encoded_count > 0,
            "expected at least one real sound effect in the local cache"
        );
    }

    #[test]
    #[ignore]
    fn censor_does_not_panic() {
        let mut boot = BootSequence::new(std::path::Path::new("cache"), false, false, "127.0.0.1", false, crate::config::BASE_SCENE_SIZE);
        loop {
            if let StepOutcome::Done = boot.step() {
                break;
            }
        }
        let (_title_screen, assets) = boot.finish();

        let long_a = "a".repeat(200);
        let samples = [
            "",
            " ",
            "hello world",
            "HELLO WORLD",
            "fuck you noob",
            "visit www.example.com for more info",
            "my ip is 192.168.0.1 call me",
            "f u c k",
            "f()ck th1s sh1t",
            "cook's assistant quest is great",
            long_a.as_str(),
            "!!!***???...,,,",
            "100 200 300 400",
            "a@b.c",
        ];
        for sample in samples {
            let result = crate::censor::censor(&assets.censor_data, sample);
            println!("{sample:?} -> {result:?}");
        }
    }
}
