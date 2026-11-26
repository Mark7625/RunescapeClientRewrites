use crate::cache::Archive;
use crate::util::parallel_load_until_failure;
use super::{IndexedImage, Sprite};

pub struct Minimap {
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
}

fn rand_i32(bound: i32) -> i32 {
    (crate::rand_util::rand_f64() * bound as f64) as i32
}
