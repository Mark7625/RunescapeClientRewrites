use crate::gfx::{DrawingArea, GameFont};

pub fn draw(drawing_area: &mut DrawingArea, font_bold: &mut GameFont, percentage: i32, text: &str) {
    drawing_area.clear();

    let center_x = drawing_area.width / 2;
    let center_y = drawing_area.height / 2;
    let bar_y = center_y - 18 - 20;

    font_bold.draw_centred_text(
        drawing_area,
        "RuneScape is loading - please wait...",
        center_x,
        center_y - 26 - 20,
        0xFFFFFF,
    );

    drawing_area.draw_unfilled_rectangle(center_x - 152, 304, 34, 0x8C1111, bar_y);
    drawing_area.draw_filled_rectangle(center_x - 150, bar_y + 2, percentage * 3, 30, 0x8C1111);
    drawing_area.draw_filled_rectangle(
        center_x - 150 + percentage * 3,
        bar_y + 2,
        300 - percentage * 3,
        30,
        0,
    );

    font_bold.draw_centred_text(drawing_area, text, center_x, center_y + 5 - 20, 0xFFFFFF);
}
