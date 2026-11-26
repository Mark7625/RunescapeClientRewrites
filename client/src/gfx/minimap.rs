use super::{DrawingArea, IndexedImage, Sprite};
use crate::cache::Archive;
use crate::definition::GameObjectDefinitionIndex;
use crate::scene::{CollisionMap, WorldController};
use crate::util::parallel_load_until_failure;

pub struct Minimap {
    pub state: i32,
    pub rotation: i32,
    pub zoom: i32,

    minimap_image_producer: DrawingArea,
    minimap_image: Sprite,
    minimap_background_image: IndexedImage,
    minimap_compass_image: Sprite,
    map_flag: Sprite,
    map_marker: Sprite,
    map_dot_item: Sprite,
    map_dot_npc: Sprite,
    map_dot_player: Sprite,
    map_dot_friend: Sprite,
    map_dot_team: Sprite,
    minimap_edge_image: Sprite,

    map_scene_image: Vec<Option<IndexedImage>>,
    map_function_image: Vec<Option<Sprite>>,

    compass_hinge_size: Vec<i32>,
    compass_width_map: Vec<i32>,
    minimap_left: Vec<i32>,
    minimap_line_width: Vec<i32>,

    // minimapHint/X/Y in Java, but storing the icon index into map_function_image rather than a
    // cloned Sprite (Java stores a reference to the shared array element; map_function_image
    // never mutates after load so the index is equivalent and avoids cloning Sprites).
    minimap_hint_count: i32,
    minimap_hint_icon: Vec<i32>,
    minimap_hint_x: Vec<i32>,
    minimap_hint_y: Vec<i32>,
}

impl Minimap {
    pub fn load(archive_media: &Archive) -> Self {
        let minimap_image = Sprite::blank(512, 512);
        let minimap_background_image = IndexedImage::new(archive_media, "mapback", 0);
        let minimap_compass_image = Sprite::from_archive(archive_media, "compass", 0);
        let map_flag = Sprite::from_archive(archive_media, "mapmarker", 0);
        let map_marker = Sprite::from_archive(archive_media, "mapmarker", 1);
        let map_dot_item = Sprite::from_archive(archive_media, "mapdots", 0);
        let map_dot_npc = Sprite::from_archive(archive_media, "mapdots", 1);
        let map_dot_player = Sprite::from_archive(archive_media, "mapdots", 2);
        let map_dot_friend = Sprite::from_archive(archive_media, "mapdots", 3);
        let map_dot_team = Sprite::from_archive(archive_media, "mapdots", 4);
        let mut minimap_edge_image = Sprite::from_archive(archive_media, "mapedge", 0);
        minimap_edge_image.trim();

        let map_scene_image =
            parallel_load_until_failure(100, |i| IndexedImage::new(archive_media, "mapscene", i));
        let map_function_image = parallel_load_until_failure(100, |i| {
            Sprite::from_archive(archive_media, "mapfunction", i)
        });

        let random_red = (rand_i32(21)) - 10;
        let random_green = (rand_i32(21)) - 10;
        let random_blue = (rand_i32(21)) - 10;
        let random_colour = (rand_i32(41)) - 20;

        let mut map_function_image = map_function_image;
        let mut map_scene_image = map_scene_image;
        for i in 0..100 {
            if let Some(sprite) = map_function_image[i].as_mut() {
                sprite.adjust_rgb(
                    random_red + random_colour,
                    random_green + random_colour,
                    random_blue + random_colour,
                );
            }
            if let Some(image) = map_scene_image[i].as_mut() {
                image.mix_palette(
                    random_red + random_colour,
                    random_green + random_colour,
                    random_blue + random_colour,
                );
            }
        }

        let mut minimap = Minimap {
            state: 0,
            rotation: 0,
            zoom: 0,
            minimap_image_producer: DrawingArea::new(172, 156),
            minimap_image,
            minimap_background_image,
            minimap_compass_image,
            map_flag,
            map_marker,
            map_dot_item,
            map_dot_npc,
            map_dot_player,
            map_dot_friend,
            map_dot_team,
            minimap_edge_image,
            map_scene_image,
            map_function_image,
            compass_hinge_size: vec![0i32; 33],
            compass_width_map: vec![0i32; 33],
            minimap_left: vec![0i32; 151],
            minimap_line_width: vec![0i32; 151],
            minimap_hint_count: 0,
            minimap_hint_icon: vec![0i32; 1000],
            minimap_hint_x: vec![0i32; 1000],
            minimap_hint_y: vec![0i32; 1000],
        };
        minimap.calculate_sizes();
        minimap
    }

    fn calculate_sizes(&mut self) {
        let width = self.minimap_background_image.width;
        for y in 0..33 {
            let mut first_x_of_line = 999;
            let mut last_x_of_line = 0;
            for x in 0..34 {
                if self.minimap_background_image.pixels[(x + y * width) as usize] == 0 {
                    if first_x_of_line == 999 {
                        first_x_of_line = x;
                    }
                    continue;
                }
                if first_x_of_line == 999 {
                    continue;
                }
                last_x_of_line = x;
                break;
            }
            self.compass_hinge_size[y as usize] = first_x_of_line;
            self.compass_width_map[y as usize] = last_x_of_line - first_x_of_line;
        }

        for y in 5..156 {
            let mut min = 999;
            let mut max = 0;
            for x in 25..172 {
                if self.minimap_background_image.pixels[(x + y * width) as usize] == 0
                    && (x > 34 || y > 34)
                {
                    if min == 999 {
                        min = x;
                    }
                    continue;
                }
                if min == 999 {
                    continue;
                }
                max = x;
                break;
            }
            self.minimap_left[(y - 5) as usize] = min - 25;
            self.minimap_line_width[(y - 5) as usize] = max - min;
        }
    }

    pub fn draw(&self, target: &mut DrawingArea) {
        self.minimap_image_producer.blit_onto(target, 550, 4);
    }

    // Port of Client.java's Minimap.setupImageProducer() - called once, before the first
    // update_image_producer() call. Draws the stone backdrop/frame that the per-frame rotate()
    // calls only ever partially overwrite (the visible circular area), relying on this staying
    // underneath for good the same way Java's persistent AWT canvas does.
    pub fn setup_image_producer(&mut self) {
        self.minimap_background_image
            .draw(&mut self.minimap_image_producer, 0, 0);
    }

    // Port of Client.java's per-frame Minimap.updateImageProducer call - map-function icons
    // (render()/offset_minimap_icons - shops, altars, etc.), ground-item/player/NPC dots (with
    // visibility/clickable filtering and friend/team differentiation), hint-icon targeting, the
    // destination flag, and the compass/map rotation are all real.
    //
    // `nearby_players`/`nearby_npcs` are pre-filtered by the caller to just the visible,
    // minimap-eligible ones (`player.isVisible()`; `npc.isVisible()` plus the childrenIDs/
    // visibleMinimap/clickable resolution) - `nearby_players` also carries a dot-kind per entry
    // (0=plain, 1=friend, 2=team - resolved from World::friends/Player::resolve_team, which this
    // module doesn't know about). `hint_target`/`destination_target` are likewise already
    // resolved to local-player-relative (x, y) by the caller, which has the npcs/players arrays
    // and region base this needs; `destination_target` is always `None` today since this port
    // has no doWalkTo (click-to-walk/pathfinding) to ever set a destination - see AGENTS.md.
    #[allow(clippy::too_many_arguments)]
    pub fn update_image_producer(
        &mut self,
        camera_horizontal: i32,
        local_x: i32,
        local_y: i32,
        nearby_players: &[(i32, i32, i32)],
        nearby_npcs: &[(i32, i32)],
        ground_items: &[Vec<Vec<(i32, i32)>>],
        hint_target: Option<(i32, i32)>,
        // Java's destinationX/destinationY (the click-to-walk target flag) - `None` matches
        // Java's `destinationX == 0` ("no destination") sentinel, already-resolved to
        // local-player-relative minimap coordinates by the caller, same as hint_target above.
        // Real draw logic below, but this port has no doWalkTo (click-to-walk/pathfinding) to
        // ever set this to `Some` yet - see AGENTS.md - so every current caller passes `None`.
        destination_target: Option<(i32, i32)>,
        sine: &[i32],
        cosine: &[i32],
    ) {
        if self.state == 2 {
            let background_pixels = &self.minimap_background_image.pixels;
            for (p, &bg) in background_pixels.iter().enumerate() {
                if bg == 0 {
                    self.minimap_image_producer.pixels[p] = 0;
                }
            }
            self.minimap_compass_image.rotate(
                &mut self.minimap_image_producer,
                33,
                camera_horizontal,
                &self.compass_width_map,
                256,
                &self.compass_hinge_size,
                25,
                0,
                0,
                33,
                25,
            );
            return;
        }

        let angle = (camera_horizontal + self.rotation) & 0x7ff;
        let centre_x = 48 + local_x / 32;
        let centre_y = 464 - local_y / 32;
        self.minimap_image.rotate(
            &mut self.minimap_image_producer,
            151,
            angle,
            &self.minimap_line_width,
            (256 + self.zoom) as i32,
            &self.minimap_left,
            centre_y,
            5,
            25,
            146,
            centre_x,
        );
        self.minimap_compass_image.rotate(
            &mut self.minimap_image_producer,
            33,
            camera_horizontal,
            &self.compass_width_map,
            256,
            &self.compass_hinge_size,
            25,
            0,
            0,
            33,
            25,
        );

        for icon in 0..self.minimap_hint_count as usize {
            let map_x = (self.minimap_hint_x[icon] * 4 + 2) - local_x / 32;
            let map_y = (self.minimap_hint_y[icon] * 4 + 2) - local_y / 32;
            if let Some(sprite) =
                self.map_function_image[self.minimap_hint_icon[icon] as usize].as_ref()
            {
                draw_sprite(
                    &mut self.minimap_image_producer,
                    &self.minimap_background_image,
                    sprite,
                    self.rotation,
                    self.zoom,
                    camera_horizontal,
                    sine,
                    cosine,
                    map_x,
                    map_y,
                );
            }
        }

        for x in 0..104 {
            for y in 0..104 {
                if !ground_items[x][y].is_empty() {
                    let map_x = (x as i32 * 4 + 2) - local_x / 32;
                    let map_y = (y as i32 * 4 + 2) - local_y / 32;
                    draw_sprite(
                        &mut self.minimap_image_producer,
                        &self.minimap_background_image,
                        &self.map_dot_item,
                        self.rotation,
                        self.zoom,
                        camera_horizontal,
                        sine,
                        cosine,
                        map_x,
                        map_y,
                    );
                }
            }
        }

        for &(x, y) in nearby_npcs {
            let map_x = x / 32 - local_x / 32;
            let map_y = y / 32 - local_y / 32;
            draw_sprite(
                &mut self.minimap_image_producer,
                &self.minimap_background_image,
                &self.map_dot_npc,
                self.rotation,
                self.zoom,
                camera_horizontal,
                sine,
                cosine,
                map_x,
                map_y,
            );
        }
        for &(x, y, dot_kind) in nearby_players {
            let map_x = x / 32 - local_x / 32;
            let map_y = y / 32 - local_y / 32;
            let sprite = match dot_kind {
                1 => &self.map_dot_friend,
                2 => &self.map_dot_team,
                _ => &self.map_dot_player,
            };
            draw_sprite(
                &mut self.minimap_image_producer,
                &self.minimap_background_image,
                sprite,
                self.rotation,
                self.zoom,
                camera_horizontal,
                sine,
                cosine,
                map_x,
                map_y,
            );
        }

        if let Some((map_x, map_y)) = hint_target {
            draw_target(
                &mut self.minimap_image_producer,
                &self.minimap_background_image,
                &self.minimap_edge_image,
                &self.map_marker,
                self.rotation,
                self.zoom,
                camera_horizontal,
                sine,
                cosine,
                map_y,
                map_x,
            );
        }

        if let Some((map_x, map_y)) = destination_target {
            draw_sprite(
                &mut self.minimap_image_producer,
                &self.minimap_background_image,
                &self.map_flag,
                self.rotation,
                self.zoom,
                camera_horizontal,
                sine,
                cosine,
                map_x,
                map_y,
            );
        }

        self.minimap_image_producer
            .draw_filled_rectangle(97, 78, 3, 3, 0xffffff);
    }

    // Port of Minimap.render() - repaints the minimap's terrain, scenery lines/backdrops, and
    // map-function hint icons for the given plane. Called once per load_region() and whenever
    // the player's plane changes (see game_screen.rs).
    pub fn render(
        &mut self,
        world_controller: &WorldController,
        plane: i32,
        tile_flags: &[Vec<Vec<i32>>],
        collision_map: &[CollisionMap],
        game_object_defs: &GameObjectDefinitionIndex,
    ) {
        for pixel in self.minimap_image.pixels.iter_mut() {
            *pixel = 0;
        }

        for y in 1..103 {
            let mut pixel = (24628 + (103 - y) * 512 * 4) as usize;
            for x in 1..103 {
                if (tile_flags[plane as usize][x as usize][y as usize] & 0x18) == 0 {
                    world_controller.draw_minimap_tile(
                        x,
                        y,
                        plane,
                        &mut self.minimap_image.pixels,
                        pixel,
                    );
                }
                if plane < 3 && (tile_flags[(plane + 1) as usize][x as usize][y as usize] & 8) != 0
                {
                    world_controller.draw_minimap_tile(
                        x,
                        y,
                        plane + 1,
                        &mut self.minimap_image.pixels,
                        pixel,
                    );
                }
                pixel += 4;
            }
        }

        let primary_colour = (((238 + rand_i32(21)) - 10) << 16)
            + (((238 + rand_i32(21)) - 10) << 8)
            + ((238 + rand_i32(21)) - 10);
        let secondary_colour = ((238 + rand_i32(21)) - 10) << 16;
        for y in 1..103 {
            for x in 1..103 {
                if (tile_flags[plane as usize][x as usize][y as usize] & 0x18) == 0 {
                    self.draw_minimap_scene(
                        world_controller,
                        primary_colour,
                        secondary_colour,
                        x,
                        y,
                        plane,
                        game_object_defs,
                    );
                }
                if plane < 3 && (tile_flags[(plane + 1) as usize][x as usize][y as usize] & 8) != 0
                {
                    self.draw_minimap_scene(
                        world_controller,
                        primary_colour,
                        secondary_colour,
                        x,
                        y,
                        plane + 1,
                        game_object_defs,
                    );
                }
            }
        }

        self.offset_minimap_icons(world_controller, collision_map, plane, game_object_defs);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_minimap_scene(
        &mut self,
        world_controller: &WorldController,
        line_colour: i32,
        interactive_colour: i32,
        x: i32,
        y: i32,
        z: i32,
        game_object_defs: &GameObjectDefinitionIndex,
    ) {
        let uid = world_controller.get_wall_object_hash(x, y, z);
        if uid != 0 {
            let config = world_controller.get_config(uid, x, y, z);
            let direction = (config >> 6) & 3;
            let type_ = config & 0x1f;
            let colour = if uid > 0 {
                interactive_colour
            } else {
                line_colour
            };
            let pixel = (24624 + x * 4 + (103 - y) * 512 * 4) as usize;
            let object_id = (uid >> 14) & 0x7fff;
            let definition = game_object_defs.get_definition(object_id);
            if definition.map_scene != -1 {
                self.draw_map_scene_backdrop(
                    definition.map_scene,
                    definition.size_x,
                    definition.size_y,
                    x,
                    y,
                );
            } else {
                if type_ == 0 || type_ == 2 {
                    match direction {
                        0 => {
                            self.minimap_image.pixels[pixel] = colour;
                            self.minimap_image.pixels[pixel + 512] = colour;
                            self.minimap_image.pixels[pixel + 1024] = colour;
                            self.minimap_image.pixels[pixel + 1536] = colour;
                        }
                        1 => {
                            self.minimap_image.pixels[pixel] = colour;
                            self.minimap_image.pixels[pixel + 1] = colour;
                            self.minimap_image.pixels[pixel + 2] = colour;
                            self.minimap_image.pixels[pixel + 3] = colour;
                        }
                        2 => {
                            self.minimap_image.pixels[pixel + 3] = colour;
                            self.minimap_image.pixels[pixel + 3 + 512] = colour;
                            self.minimap_image.pixels[pixel + 3 + 1024] = colour;
                            self.minimap_image.pixels[pixel + 3 + 1536] = colour;
                        }
                        3 => {
                            self.minimap_image.pixels[pixel + 1536] = colour;
                            self.minimap_image.pixels[pixel + 1536 + 1] = colour;
                            self.minimap_image.pixels[pixel + 1536 + 2] = colour;
                            self.minimap_image.pixels[pixel + 1536 + 3] = colour;
                        }
                        _ => {}
                    }
                }
                if type_ == 3 {
                    match direction {
                        0 => self.minimap_image.pixels[pixel] = colour,
                        1 => self.minimap_image.pixels[pixel + 3] = colour,
                        2 => self.minimap_image.pixels[pixel + 3 + 1536] = colour,
                        3 => self.minimap_image.pixels[pixel + 1536] = colour,
                        _ => {}
                    }
                }
                if type_ == 2 {
                    match direction {
                        3 => {
                            self.minimap_image.pixels[pixel] = colour;
                            self.minimap_image.pixels[pixel + 512] = colour;
                            self.minimap_image.pixels[pixel + 1024] = colour;
                            self.minimap_image.pixels[pixel + 1536] = colour;
                        }
                        0 => {
                            self.minimap_image.pixels[pixel] = colour;
                            self.minimap_image.pixels[pixel + 1] = colour;
                            self.minimap_image.pixels[pixel + 2] = colour;
                            self.minimap_image.pixels[pixel + 3] = colour;
                        }
                        1 => {
                            self.minimap_image.pixels[pixel + 3] = colour;
                            self.minimap_image.pixels[pixel + 3 + 512] = colour;
                            self.minimap_image.pixels[pixel + 3 + 1024] = colour;
                            self.minimap_image.pixels[pixel + 3 + 1536] = colour;
                        }
                        2 => {
                            self.minimap_image.pixels[pixel + 1536] = colour;
                            self.minimap_image.pixels[pixel + 1536 + 1] = colour;
                            self.minimap_image.pixels[pixel + 1536 + 2] = colour;
                            self.minimap_image.pixels[pixel + 1536 + 3] = colour;
                        }
                        _ => {}
                    }
                }
            }
        }

        let uid = world_controller.get_interactible_object_hash(x, y, z);
        if uid != 0 {
            let config = world_controller.get_config(uid, x, y, z);
            let direction = (config >> 6) & 3;
            let type_ = config & 0x1f;
            let object_id = (uid >> 14) & 0x7fff;
            let definition = game_object_defs.get_definition(object_id);
            if definition.map_scene != -1 {
                self.draw_map_scene_backdrop(
                    definition.map_scene,
                    definition.size_x,
                    definition.size_y,
                    x,
                    y,
                );
            } else if type_ == 9 {
                let colour = if uid > 0 { 0xee0000 } else { 0xeeeeee };
                let pixel = (24624 + x * 4 + (103 - y) * 512 * 4) as usize;
                if direction == 0 || direction == 2 {
                    self.minimap_image.pixels[pixel + 1536] = colour;
                    self.minimap_image.pixels[pixel + 1024 + 1] = colour;
                    self.minimap_image.pixels[pixel + 512 + 2] = colour;
                    self.minimap_image.pixels[pixel + 3] = colour;
                } else {
                    self.minimap_image.pixels[pixel] = colour;
                    self.minimap_image.pixels[pixel + 512 + 1] = colour;
                    self.minimap_image.pixels[pixel + 1024 + 2] = colour;
                    self.minimap_image.pixels[pixel + 1536 + 3] = colour;
                }
            }
        }

        let uid = world_controller.get_ground_decoration_hash(x, y, z);
        if uid != 0 {
            let object_id = (uid >> 14) & 0x7fff;
            let definition = game_object_defs.get_definition(object_id);
            if definition.map_scene != -1 {
                self.draw_map_scene_backdrop(
                    definition.map_scene,
                    definition.size_x,
                    definition.size_y,
                    x,
                    y,
                );
            }
        }
    }

    // Shared by draw_minimap_scene()'s three mapScene backdrop blits (IndexedImage.draw() onto
    // the Sprite acting as its own raster, matching Java's Sprite.initDrawingArea() making the
    // Sprite the active drawing target).
    fn draw_map_scene_backdrop(
        &mut self,
        map_scene: i32,
        size_x: i32,
        size_y: i32,
        x: i32,
        y: i32,
    ) {
        let Some(background) = self.map_scene_image[map_scene as usize].as_ref() else {
            return;
        };
        let background_x = (size_x * 4 - background.width) / 2;
        let background_y = (size_y * 4 - background.height) / 2;
        let dest_x = 48 + x * 4 + background_x;
        let dest_y = 48 + (104 - y - size_y) * 4 + background_y;
        let pixels = std::mem::take(&mut self.minimap_image.pixels);
        let mut target =
            DrawingArea::from_pixels(self.minimap_image.width, self.minimap_image.height, pixels);
        background.draw(&mut target, dest_x, dest_y);
        self.minimap_image.pixels = target.pixels;
    }

    // Port of Minimap.offsetMinimapIcons() - collects one map-function hint icon per ground
    // decoration that has a non-negative GameObjectDefinition.icon, nudging shop/altar-style
    // icons (should_move_icon()) a few tiles off their anchor object the same way Java does.
    fn offset_minimap_icons(
        &mut self,
        world_controller: &WorldController,
        collision_map: &[CollisionMap],
        plane: i32,
        game_object_defs: &GameObjectDefinitionIndex,
    ) {
        self.minimap_hint_count = 0;
        for x in 0..104 {
            for y in 0..104 {
                let mut hash = world_controller.get_ground_decoration_hash(x, y, plane);
                if hash != 0 {
                    hash = (hash >> 14) & 0x7fff;
                    let icon = game_object_defs.get_definition(hash).icon;
                    if icon >= 0 {
                        let mut draw_point_x = x;
                        let mut draw_point_y = y;
                        if Self::should_move_icon(icon) {
                            let clipping_flags = &collision_map[plane as usize].clipping_data;
                            for _ in 0..10 {
                                let random_direction = rand_i32(4);
                                if random_direction == 0
                                    && draw_point_x > 0
                                    && draw_point_x > x - 3
                                    && (clipping_flags[(draw_point_x - 1) as usize]
                                        [draw_point_y as usize]
                                        & 0x1280108)
                                        == 0
                                {
                                    draw_point_x -= 1;
                                }
                                if random_direction == 1
                                    && draw_point_x < 103
                                    && draw_point_x < x + 3
                                    && (clipping_flags[(draw_point_x + 1) as usize]
                                        [draw_point_y as usize]
                                        & 0x1280180)
                                        == 0
                                {
                                    draw_point_x += 1;
                                }
                                if random_direction == 2
                                    && draw_point_y > 0
                                    && draw_point_y > y - 3
                                    && (clipping_flags[draw_point_x as usize]
                                        [(draw_point_y - 1) as usize]
                                        & 0x1280102)
                                        == 0
                                {
                                    draw_point_y -= 1;
                                }
                                if random_direction == 3
                                    && draw_point_y < 103
                                    && draw_point_y < y + 3
                                    && (clipping_flags[draw_point_x as usize]
                                        [(draw_point_y + 1) as usize]
                                        & 0x1280120)
                                        == 0
                                {
                                    draw_point_y += 1;
                                }
                            }
                        }

                        let count = self.minimap_hint_count as usize;
                        self.minimap_hint_icon[count] = icon;
                        self.minimap_hint_x[count] = draw_point_x;
                        self.minimap_hint_y[count] = draw_point_y;
                        self.minimap_hint_count += 1;
                    }
                }
            }
        }
    }

    fn should_move_icon(icon: i32) -> bool {
        icon != 22
            && icon != 29
            && icon != 34
            && icon != 36
            && icon != 46
            && icon != 47
            && icon != 48
    }
}

// Free function (rather than a method) so callers can pass any of Minimap's sprite fields
// alongside &mut self.minimap_image_producer/&self.minimap_background_image without the
// `&mut self` + `&self.field` borrow conflict a method taking `&mut self` would hit.
#[allow(clippy::too_many_arguments)]
fn draw_sprite(
    minimap_image_producer: &mut DrawingArea,
    minimap_background_image: &IndexedImage,
    sprite: &Sprite,
    rotation: i32,
    zoom: i32,
    camera_horizontal: i32,
    sine: &[i32],
    cosine: &[i32],
    x: i32,
    y: i32,
) {
    let angle = ((camera_horizontal + rotation) & 0x7ff) as usize;
    let l = x * x + y * y;
    if l > 6400 {
        return;
    }
    let mut sine_angle = sine[angle];
    let mut cosine_angle = cosine[angle];
    sine_angle = (sine_angle * 256) / (zoom + 256);
    cosine_angle = (cosine_angle * 256) / (zoom + 256);
    let sprite_offset_x = (y * sine_angle + x * cosine_angle) >> 16;
    let sprite_offset_y = (y * cosine_angle - x * sine_angle) >> 16;
    let draw_x = (94 + sprite_offset_x) - sprite.max_width / 2 + 4;
    let draw_y = 83 - sprite_offset_y - sprite.max_height / 2 - 4;
    if l > 2500 {
        sprite.draw_masked(
            minimap_background_image,
            minimap_image_producer,
            draw_y,
            draw_x,
        );
    } else {
        sprite.draw_image(minimap_image_producer, draw_x, draw_y);
    }
}

// Port of Minimap.drawTarget() - the flashing hint-icon marker (quest/NPC/player). Near the
// minimap's edge it draws the small rotating off-screen-target arrow sprite instead of the
// marker itself, pointing toward (x, y) - same free-function treatment as draw_sprite, for the
// same borrow reason.
#[allow(clippy::too_many_arguments)]
fn draw_target(
    minimap_image_producer: &mut DrawingArea,
    minimap_background_image: &IndexedImage,
    minimap_edge_image: &Sprite,
    sprite: &Sprite,
    rotation: i32,
    zoom: i32,
    camera_horizontal: i32,
    sine: &[i32],
    cosine: &[i32],
    y: i32,
    x: i32,
) {
    let l = x * x + y * y;
    if l > 4225 && l < 0x15f90 {
        let angle = ((camera_horizontal + rotation) & 0x7ff) as usize;
        let mut sine_angle = sine[angle];
        let mut cosine_angle = cosine[angle];
        sine_angle = (sine_angle * 256) / (zoom + 256);
        cosine_angle = (cosine_angle * 256) / (zoom + 256);
        let l1 = (y * sine_angle + x * cosine_angle) >> 16;
        let i2 = (y * cosine_angle - x * sine_angle) >> 16;
        let d = (l1 as f64).atan2(i2 as f64);
        let random_x = (d.sin() * 63.0) as i32;
        let random_y = (d.cos() * 57.0) as i32;
        minimap_edge_image.rotate_simple(minimap_image_producer, 88 + random_x, 63 - random_y, d);
    } else {
        draw_sprite(
            minimap_image_producer,
            minimap_background_image,
            sprite,
            rotation,
            zoom,
            camera_horizontal,
            sine,
            cosine,
            x,
            y,
        );
    }
}

fn rand_i32(bound: i32) -> i32 {
    (crate::rand_util::rand_f64() * bound as f64) as i32
}
