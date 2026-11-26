// Port of OnDemandData.java - one in-flight (or completed) live on-demand fetch request/result.
// Only meaningful alongside OnDemandFetcher's live request/response protocol, which is a
// documented scope boundary (see README.md/ondemand.rs) - no code in this port constructs one
// of these yet, but the type itself is a trivial, complete, standalone port either way.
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
