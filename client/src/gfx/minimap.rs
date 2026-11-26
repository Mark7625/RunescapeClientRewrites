use crate::cache::Archive;
use crate::util::parallel_load_until_failure;
use super::{DrawingArea, IndexedImage, Sprite};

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

        let map_scene_image = parallel_load_until_failure(100, |i| IndexedImage::new(archive_media, "mapscene", i));
        let map_function_image = parallel_load_until_failure(100, |i| Sprite::from_archive(archive_media, "mapfunction", i));

        let random_red = (rand_i32(21)) - 10;
        let random_green = (rand_i32(21)) - 10;
        let random_blue = (rand_i32(21)) - 10;
        let random_colour = (rand_i32(41)) - 20;

        let mut map_function_image = map_function_image;
        let mut map_scene_image = map_scene_image;
        for i in 0..100 {
            if let Some(sprite) = map_function_image[i].as_mut() {
                sprite.adjust_rgb(random_red + random_colour, random_green + random_colour, random_blue + random_colour);
            }
            if let Some(image) = map_scene_image[i].as_mut() {
                image.mix_palette(random_red + random_colour, random_green + random_colour, random_blue + random_colour);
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
                if self.minimap_background_image.pixels[(x + y * width) as usize] == 0 && (x > 34 || y > 34) {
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
        self.minimap_background_image.draw(&mut self.minimap_image_producer, 0, 0);
    }

    // Port of Client.java's per-frame Minimap.updateImageProducer call, simplified: ground
    // items, hint icons, and friends-list highlighting are skipped since nothing tracks that
    // state yet (see AGENTS.md) - player/NPC dots and the compass/map rotation are real.
    #[allow(clippy::too_many_arguments)]
    pub fn update_image_producer(
        &mut self,
        camera_horizontal: i32,
        local_x: i32,
        local_y: i32,
        nearby_players: &[(i32, i32)],
        nearby_npcs: &[(i32, i32)],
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

        for &(x, y) in nearby_npcs {
            let map_x = x / 32 - local_x / 32;
            let map_y = y / 32 - local_y / 32;
            self.draw_sprite_clone(0, camera_horizontal, sine, cosine, map_x, map_y);
        }
        for &(x, y) in nearby_players {
            let map_x = x / 32 - local_x / 32;
            let map_y = y / 32 - local_y / 32;
            self.draw_sprite_clone(1, camera_horizontal, sine, cosine, map_x, map_y);
        }

        self.minimap_image_producer.draw_filled_rectangle(97, 78, 3, 3, 0xffffff);
    }

    // `sprite_kind` picks which dot since Minimap can't borrow both &mut self and &self.<sprite>
    // at once here - 0=npc dot, 1=player dot (friend/team dots are skipped, see the comment on
    // update_image_producer).
    fn draw_sprite_clone(&mut self, sprite_kind: i32, camera_horizontal: i32, sine: &[i32], cosine: &[i32], x: i32, y: i32) {
        let angle = ((camera_horizontal + self.rotation) & 0x7ff) as usize;
        let l = x * x + y * y;
        if l > 6400 {
            return;
        }
        let mut sine_angle = sine[angle];
        let mut cosine_angle = cosine[angle];
        sine_angle = (sine_angle * 256) / (self.zoom + 256);
        cosine_angle = (cosine_angle * 256) / (self.zoom + 256);
        let sprite_offset_x = (y * sine_angle + x * cosine_angle) >> 16;
        let sprite_offset_y = (y * cosine_angle - x * sine_angle) >> 16;

        let sprite = if sprite_kind == 0 { &self.map_dot_npc } else { &self.map_dot_player };
        let draw_x = (94 + sprite_offset_x) - sprite.max_width / 2 + 4;
        let draw_y = 83 - sprite_offset_y - sprite.max_height / 2 - 4;
        if l > 2500 {
            sprite.draw_masked(&self.minimap_background_image, &mut self.minimap_image_producer, draw_y, draw_x);
        } else {
            sprite.draw_image(&mut self.minimap_image_producer, draw_x, draw_y);
        }
    }
}

fn rand_i32(bound: i32) -> i32 {
    (crate::rand_util::rand_f64() * bound as f64) as i32
}
