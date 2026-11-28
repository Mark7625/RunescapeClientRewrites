pub struct OnDemandData {
    pub data_type: i32,
    pub buffer: Option<Vec<u8>>,
    pub id: i32,
    pub incomplete: bool,
    pub loop_cycle: i32,
}

impl Default for OnDemandData {
    fn default() -> Self {
        OnDemandData {
            data_type: 0,
            buffer: None,
            id: 0,
            incomplete: true,
            loop_cycle: 0,
        }
    }
}
