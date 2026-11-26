use std::fs::File;
use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use crate::audio::EffectTable;
use crate::bench::BootTimer;
use crate::cache::{Archive, FileCache};
use crate::censor::CensorData;
use crate::definition::{
    AnimationSequence, EntityDefinitionIndex, FloorDefinition, GameObjectDefinitionIndex, IdentityKit, ItemDefinitionIndex, SpotAnimation, VarBit, Varp,
};
use crate::gfx::{DrawingArea, GameFont, IndexedImage, Minimap, Sprite};
use crate::ondemand::OnDemandInfo;
use crate::rasterizer::Rasterizer;
use crate::rs_interface::{self, RSInterface};
use crate::scene::{CollisionMap, WorldController};
use crate::screen::{loading_screen, TitleScreen};
use crate::util::load_until_failure;

pub struct GameAssets {
    pub tile_flags: Vec<u8>,
    pub vertex_heights: Vec<i32>,
    pub world_controller: WorldController,
    pub collision_maps: Vec<CollisionMap>,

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

    // On-demand models/animations/maps/music fetched below are only counted, not kept, since
    // nothing uses them yet (no model/animation/map renderer ported). "Fetched" means
    // successfully decompressed from the local per-type cache; our local cache always wins
    // here since we don't implement the on-demand network protocol or its CRC-mismatch gate.
    pub models_fetched: i32,
    pub models_requested: i32,
    pub animations_fetched: i32,
    pub animations_requested: i32,
    pub maps_fetched: i32,
    pub maps_requested: i32,
    pub midi_fetched: bool,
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
    let data = cache.decompress(index).unwrap_or_else(|| panic!("failed to decompress archive {index} ({name})"));
    Archive::new(data)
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
    cache: FileCache,
    stage: Stage,
    timer: BootTimer,

    font_bold: Option<GameFont>,
    title_screen: Option<TitleScreen>,
    archive_interface: Option<Archive>,
    archive_media: Option<Archive>,
    on_demand: Option<OnDemandInfo>,

    tile_flags: Vec<u8>,
    vertex_heights: Vec<i32>,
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
    pub fn new(cache_dir: &Path) -> Self {
        let mut timer = BootTimer::new();
        timer.record(0, "Loading...");

        let mut cache = open_cache(cache_dir, "main_file_cache.idx0", 1);

        let archive_title = load_archive(&mut cache, 1, "title");
        timer.record(5, "Title archive loaded");

        let font_small = GameFont::new("p11_full", &archive_title, false);
        let font_bold = GameFont::new("b12_full", &archive_title, false);
        timer.record(8, "Fonts loaded");

        let title_screen = TitleScreen::new(&archive_title, font_small, font_bold);
        timer.record(12, "Title screen sprites loaded");

        // font_bold was moved into TitleScreen - load a second instance for the loading bar
        // itself (cheap, local cache read).
        let font_bold = GameFont::new("b12_full", &archive_title, false);

        BootSequence {
            cache_dir: cache_dir.to_path_buf(),
            cache,
            stage: Stage::Start,
            timer,
            font_bold: Some(font_bold),
            title_screen: Some(title_screen),
            archive_interface: None,
            archive_media: None,
            on_demand: None,
            tile_flags: Vec::new(),
            vertex_heights: Vec::new(),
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
                let archive_config = load_archive(&mut self.cache, 2, "config");
                self.timer.record(15, "Config archive loaded");

                self.animation_sequences = AnimationSequence::unpack_config(&archive_config);
                self.game_object_definition_index = Some(GameObjectDefinitionIndex::load(&archive_config));
                self.floor_definitions = FloorDefinition::load(&archive_config);
                self.item_definition_index = Some(ItemDefinitionIndex::load(&archive_config));
                self.entity_definition_index = Some(EntityDefinitionIndex::load(&archive_config));
                self.identity_kits = IdentityKit::load(&archive_config);
                self.spot_animations = SpotAnimation::load(&archive_config);
                self.varps = Varp::load(&archive_config);
                self.var_bits = VarBit::load(&archive_config);
                self.timer.record(20, "Config unpacked");

                self.stage = Stage::LoadConfig;
                StepOutcome::InProgress { percent: 20, label: "Unpacking config".into() }
            }
            Stage::LoadConfig => {
                let archive_interface = load_archive(&mut self.cache, 3, "interface");
                self.timer.record(25, "Interface archive loaded");
                self.archive_interface = Some(archive_interface);
                self.stage = Stage::LoadInterface;
                StepOutcome::InProgress { percent: 25, label: "Unpacking interfaces".into() }
            }
            Stage::LoadInterface => {
                let archive_media = load_archive(&mut self.cache, 4, "media");
                self.timer.record(30, "Media archive loaded");
                self.archive_media = Some(archive_media);
                self.stage = Stage::LoadMedia;
                StepOutcome::InProgress { percent: 30, label: "Requesting 2d graphics".into() }
            }
            Stage::LoadMedia => {
                let archive_textures = load_archive(&mut self.cache, 6, "textures");
                self.timer.record(35, "Textures archive loaded");

                let mut rasterizer = Rasterizer::new(true);
                rasterizer.unpack_textures(&archive_textures);
                rasterizer.calculate_palette(0.8);
                rasterizer.reset_textures();
                self.rasterizer = Some(rasterizer);
                self.timer.record(40, "Textures unpacked");

                self.stage = Stage::LoadTextures;
                StepOutcome::InProgress { percent: 40, label: "Unpacking textures".into() }
            }
            Stage::LoadTextures => {
                let archive_wordenc = load_archive(&mut self.cache, 7, "wordenc");
                self.timer.record(45, "Wordenc archive loaded");
                self.censor_data = Some(CensorData::load(&archive_wordenc));
                self.timer.record(47, "Word filter unpacked");
                self.stage = Stage::LoadWordenc;
                StepOutcome::InProgress { percent: 47, label: "Requesting chat system".into() }
            }
            Stage::LoadWordenc => {
                let archive_sounds = load_archive(&mut self.cache, 8, "sounds");
                let sounds_data = archive_sounds.decompress_file("sounds.dat").unwrap();
                self.timer.record(50, "Sounds archive loaded");
                self.effect_table = Some(EffectTable::load(&sounds_data));
                self.timer.record(53, "Sound effects unpacked");
                self.stage = Stage::LoadSounds;
                StepOutcome::InProgress { percent: 53, label: "Unpacking sounds".into() }
            }
            Stage::LoadSounds => {
                self.tile_flags = vec![0u8; 4 * 104 * 104];
                self.vertex_heights = vec![0i32; 4 * 105 * 105];
                self.world_controller = Some(WorldController::new());
                self.collision_maps = (0..4).map(|_| CollisionMap::new()).collect();
                self.timer.record(56, "Scene arrays allocated");
                self.stage = Stage::AllocateSceneArrays;
                StepOutcome::InProgress { percent: 56, label: "Preparing game engine".into() }
            }
            Stage::AllocateSceneArrays => {
                let archive_media = self.archive_media.as_ref().expect("media archive missing");
                let archive_interface = self.archive_interface.as_ref().expect("interface archive missing");

                let inventory_background_image = IndexedImage::new(archive_media, "invback", 0);
                let chat_background_image = IndexedImage::new(archive_media, "chatback", 0);
                let minimap = Minimap::load(archive_media);
                let back_base_1_image = IndexedImage::new(archive_media, "backbase1", 0);
                let back_base_2_image = IndexedImage::new(archive_media, "backbase2", 0);
                let back_hmid_1_image = IndexedImage::new(archive_media, "backhmid1", 0);
                let side_icon_image = (0..13).map(|i| IndexedImage::new(archive_media, "sideicons", i)).collect();

                let hit_mark_image = load_until_failure(20, |i| Sprite::from_archive(archive_media, "hitmarks", i));
                let head_icons = load_until_failure(20, |i| Sprite::from_archive(archive_media, "headicons", i));

                let crosses = (0..8).map(|i| Sprite::from_archive(archive_media, "cross", i)).collect();

                let scroll_bar_up = IndexedImage::new(archive_media, "scrollbar", 0);
                let scroll_bar_down = IndexedImage::new(archive_media, "scrollbar", 1);
                let red_stone_1 = IndexedImage::new(archive_media, "redstone1", 0);
                let red_stone_2 = IndexedImage::new(archive_media, "redstone2", 0);
                let red_stone_3 = IndexedImage::new(archive_media, "redstone3", 0);
                let mut red_stone_1_2 = IndexedImage::new(archive_media, "redstone1", 0);
                red_stone_1_2.flip_horizontally();
                let mut red_stone_2_2 = IndexedImage::new(archive_media, "redstone2", 0);
                red_stone_2_2.flip_horizontally();
                let mut red_stone_1_3 = IndexedImage::new(archive_media, "redstone1", 0);
                red_stone_1_3.flip_vertically();
                let mut red_stone_2_3 = IndexedImage::new(archive_media, "redstone2", 0);
                red_stone_2_3.flip_vertically();
                let mut red_stone_3_2 = IndexedImage::new(archive_media, "redstone3", 0);
                red_stone_3_2.flip_vertically();
                let mut red_stone_1_4 = IndexedImage::new(archive_media, "redstone1", 0);
                red_stone_1_4.flip_horizontally();
                red_stone_1_4.flip_vertically();
                let mut red_stone_2_4 = IndexedImage::new(archive_media, "redstone2", 0);
                red_stone_2_4.flip_horizontally();
                red_stone_2_4.flip_vertically();
                let mod_icons = (0..2).map(|i| IndexedImage::new(archive_media, "mod_icons", i)).collect();

                let back_left_ip1 = rsimage_producer(&Sprite::from_archive(archive_media, "backleft1", 0));
                let back_left_ip2 = rsimage_producer(&Sprite::from_archive(archive_media, "backleft2", 0));
                let back_right_ip1 = rsimage_producer(&Sprite::from_archive(archive_media, "backright1", 0));
                let back_right_ip2 = rsimage_producer(&Sprite::from_archive(archive_media, "backright2", 0));
                let back_top_ip1 = rsimage_producer(&Sprite::from_archive(archive_media, "backtop1", 0));
                let back_vmid_ip1 = rsimage_producer(&Sprite::from_archive(archive_media, "backvmid1", 0));
                let back_vmid_ip2 = rsimage_producer(&Sprite::from_archive(archive_media, "backvmid2", 0));
                let back_vmid_ip3 = rsimage_producer(&Sprite::from_archive(archive_media, "backvmid3", 0));
                let back_vmid_ip2_2 = rsimage_producer(&Sprite::from_archive(archive_media, "backhmid2", 0));

                self.timer.record(70, "Media unpacked");

                let rs_interfaces = rs_interface::unpack(archive_interface, Some(archive_media));
                self.timer.record(80, "Interfaces unpacked");

                self.archive_media = None;
                self.archive_interface = None;

                self.assets = Some(GameAssets {
                    tile_flags: std::mem::take(&mut self.tile_flags),
                    vertex_heights: std::mem::take(&mut self.vertex_heights),
                    world_controller: self.world_controller.take().unwrap(),
                    collision_maps: std::mem::take(&mut self.collision_maps),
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
                });

                self.stage = Stage::UnpackMedia;
                StepOutcome::InProgress { percent: 80, label: "Connecting to update server".into() }
            }
            Stage::UnpackMedia => {
                let archive_versions = load_archive(&mut self.cache, 5, "versionlist");
                let on_demand = OnDemandInfo::parse(&archive_versions);
                self.timer.record(83, "Versionlist parsed");
                self.on_demand = Some(on_demand);
                self.stage = Stage::LoadVersionList;
                StepOutcome::InProgress { percent: 83, label: "Requesting animations".into() }
            }
            Stage::LoadVersionList => {
                // Only models flagged by the client as needed at startup (bit 0 set) are
                // requested, same as Client.java's startUp().
                let on_demand = self.on_demand.as_ref().unwrap();
                let model_count = on_demand.model_count();
                let mut model_cache = open_cache(&self.cache_dir, "main_file_cache.idx1", 2);
                let mut requested = 0;
                let mut fetched = 0;
                for i in 0..model_count {
                    if (on_demand.get_model_id(i) & 1) != 0 {
                        requested += 1;
                        if model_cache.decompress(i as i32).is_some() {
                            fetched += 1;
                        }
                    }
                }
                self.timer.record(88, "Models fetched");
                if let Some(assets) = &mut self.assets {
                    assets.models_requested = requested;
                    assets.models_fetched = fetched;
                }
                self.stage = Stage::FetchModels;
                StepOutcome::InProgress { percent: 88, label: "Requesting models".into() }
            }
            Stage::FetchModels => {
                let on_demand = self.on_demand.as_ref().unwrap();
                let anim_count = on_demand.anim_count;
                let mut anim_cache = open_cache(&self.cache_dir, "main_file_cache.idx2", 3);
                let mut fetched = 0;
                for i in 0..anim_count {
                    if anim_cache.decompress(i as i32).is_some() {
                        fetched += 1;
                    }
                }
                self.timer.record(92, "Animations fetched");
                if let Some(assets) = &mut self.assets {
                    assets.animations_requested = anim_count as i32;
                    assets.animations_fetched = fetched;
                }
                self.stage = Stage::FetchAnimations;
                StepOutcome::InProgress { percent: 92, label: "Requesting maps".into() }
            }
            Stage::FetchAnimations => {
                let on_demand = self.on_demand.as_ref().unwrap();
                let coords = [(47, 48), (48, 48), (49, 48), (47, 47), (48, 47), (48, 148)];
                let mut map_cache = open_cache(&self.cache_dir, "main_file_cache.idx3", 4);
                let mut requested = 0;
                let mut fetched = 0;
                for (x, y) in coords {
                    for map_type in 0..2 {
                        let id = on_demand.get_map_id(map_type, x, y);
                        if id >= 0 {
                            requested += 1;
                            if map_cache.decompress(id).is_some() {
                                fetched += 1;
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
                StepOutcome::InProgress { percent: 96, label: "Starting game".into() }
            }
            Stage::FetchMaps => {
                let mut midi_cache = open_cache(&self.cache_dir, "main_file_cache.idx4", 5);
                let fetched = midi_cache.decompress(0).is_some();
                self.timer.record(100, "Midi fetched");
                if let Some(assets) = &mut self.assets {
                    assets.midi_fetched = fetched;
                }
                self.stage = Stage::FetchMidi;
                StepOutcome::InProgress { percent: 100, label: "Starting game".into() }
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
        (self.title_screen.take().unwrap(), self.assets.take().unwrap())
    }
}
