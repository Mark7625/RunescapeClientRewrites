// Port of CullingCluster.java - a precomputed tile/world-space bounding box used by
// Rasterizer's (unported) viewport-frustum culling to skip whole clusters of tiles at once.
// Pure data, no methods of its own in Java either.
#[derive(Default, Clone, Copy)]
pub struct CullingCluster {
    pub tile_start_x: i32,
    pub tile_end_x: i32,
    pub tile_start_y: i32,
    pub tile_end_y: i32,
    pub search_mask: i32,
    pub world_start_x: i32,
    pub world_end_x: i32,
    pub world_start_y: i32,
    pub world_end_y: i32,
    pub world_end_z: i32,
    pub world_start_z: i32,
    pub tile_distance_enum: i32,
    pub world_distance_from_camera_start_x: i32,
    pub world_distance_from_camera_end_x: i32,
    pub world_distance_from_camera_start_y: i32,
    pub world_distance_from_camera_end_y: i32,
    pub world_distance_from_camera_start_z: i32,
    pub world_distance_from_camera_end_z: i32,
}
