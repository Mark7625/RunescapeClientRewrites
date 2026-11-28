pub struct Menu {
    pub open: bool,
    pub screen_area: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub width: i32,
    pub height: i32,
    pub action_name: Vec<String>,
    pub action_id: Vec<i32>,
    pub action_data1: Vec<i32>,
    pub action_data2: Vec<i32>,
    pub action_data3: Vec<i32>,
}

impl Default for Menu {
    fn default() -> Self {
        Menu {
            open: false,
            screen_area: 0,
            offset_x: 0,
            offset_y: 0,
            width: 0,
            height: 0,
            action_name: Vec::new(),
            action_id: Vec::new(),
            action_data1: Vec::new(),
            action_data2: Vec::new(),
            action_data3: Vec::new(),
        }
    }
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn row_count(&self) -> usize {
        self.action_name.len()
    }

    pub fn reset(&mut self) {
        self.action_name.clear();
        self.action_id.clear();
        self.action_data1.clear();
        self.action_data2.clear();
        self.action_data3.clear();
        self.push("Cancel", 1107, 0, 0, 0);
    }

    pub fn push(&mut self, name: &str, id: i32, data1: i32, data2: i32, data3: i32) {
        self.action_name.push(name.to_string());
        self.action_id.push(id);
        self.action_data1.push(data1);
        self.action_data2.push(data2);
        self.action_data3.push(data3);
    }

    pub fn sort(&mut self) {
        let mut ordered = false;
        while !ordered {
            ordered = true;
            for a in 0..self.action_id.len().saturating_sub(1) {
                if self.action_id[a] < 1000 && self.action_id[a + 1] > 1000 {
                    self.action_name.swap(a, a + 1);
                    self.action_id.swap(a, a + 1);
                    self.action_data1.swap(a, a + 1);
                    self.action_data2.swap(a, a + 1);
                    self.action_data3.swap(a, a + 1);
                    ordered = false;
                }
            }
        }
    }
}
