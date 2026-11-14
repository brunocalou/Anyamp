//! What a modern skin may use without defining: window frames, title
//! bars, standard buttons and sliders, their art and colors. Anyamp's own
//! designs, drawn in code; a skin overrides any of them by id.

use super::model::Rgba;

/// The system definitions, read before the skin's.
pub const XML: &str = r##"
<WasabiXML>
<elements>
  <bitmap id="wasabi.frame.basetexture" file="sys:base"/>
  <elementalias id="component.basetexture" target="wasabi.frame.basetexture"/>
  <bitmap id="wasabi.titlebar.center.active" file="sys:title"/>
  <bitmap id="wasabi.titlebar.center.inactive" file="sys:title.inactive"/>
  <bitmap id="wasabi.frame.status" file="sys:status"/>
  <bitmap id="wasabi.button.close" file="sys:close"/>
  <bitmap id="wasabi.button.close.pressed" file="sys:close.down"/>
  <bitmap id="wasabi.button.minimize" file="sys:minimize"/>
  <bitmap id="wasabi.button.minimize.pressed" file="sys:minimize.down"/>
  <bitmap id="wasabi.button.winshade" file="sys:shade"/>
  <bitmap id="wasabi.button.winshade.pressed" file="sys:shade.down"/>
  <bitmap id="wasabi.button.normal" file="sys:button"/>
  <bitmap id="wasabi.button.hover" file="sys:button.hover"/>
  <bitmap id="wasabi.button.pressed" file="sys:button.down"/>
  <bitmap id="wasabi.button.checkbox" file="sys:check"/>
  <bitmap id="wasabi.button.checkbox.pressed" file="sys:check.on"/>
  <bitmap id="wasabi.slider.horizontal.left" file="sys:track.h.cap"/>
  <bitmap id="wasabi.slider.horizontal.middle" file="sys:track.h"/>
  <bitmap id="wasabi.slider.horizontal.right" file="sys:track.h.cap"/>
  <bitmap id="wasabi.slider.horizontal.button" file="sys:thumb"/>
  <bitmap id="wasabi.slider.horizontal.button.pressed" file="sys:thumb.down"/>
  <bitmap id="wasabi.slider.vertical.top" file="sys:track.v.cap"/>
  <bitmap id="wasabi.slider.vertical.middle" file="sys:track.v"/>
  <bitmap id="wasabi.slider.vertical.bottom" file="sys:track.v.cap"/>
  <bitmap id="wasabi.slider.vertical.button" file="sys:thumb"/>
  <bitmap id="wasabi.slider.vertical.button.pressed" file="sys:thumb.down"/>
  <bitmap id="wasabi.transparent" file="sys:clear"/>
  <bitmap id="wasabi.bitmapnotfound" file="sys:clear"/>
  <bitmap id="wasabi.frame.resizer" file="sys:resizer"/>
  <truetypefont id="wasabi.font.default" file=""/>
  <truetypefont id="studio.component.title" file=""/>
  <truetypefont id="studio.component.statusbar" file=""/>
  <truetypefont id="wasabi.font.button.normal" file=""/>
  <color id="wasabi.list.text" value="214,218,226"/>
  <color id="wasabi.list.background" value="22,24,30"/>
  <color id="wasabi.list.text.selected" value="255,255,255"/>
  <color id="wasabi.list.text.selected.background" value="58,88,160"/>
  <color id="wasabi.list.text.current" value="120,200,255"/>
  <color id="wasabi.list.item.selected" value="58,88,160"/>
  <color id="wasabi.text.color" value="220,222,230"/>
  <color id="wasabi.button.text" value="230,232,240"/>
  <color id="wasabi.component.title.foreground" value="220,222,230"/>
  <color id="wasabi.statusbar.text" value="170,176,190"/>
</elements>

<groupdef id="wasabi.titlebar" xuitag="Wasabi:TitleBar" embed_xui="window.titlebar.title">
  <layer id="mousetrap" x="0" y="0" w="0" h="0" relatw="1" relath="1" move="1"/>
  <text id="window.titlebar.title" default=":componentname" x="0" y="0" w="0" h="0" relatw="1" relath="1"
        align="center" font="studio.component.title" fontsize="11" bold="1" color="226,228,236" ghost="1"/>
</groupdef>

<groupdef id="wasabi.frame.layout">
  <layer id="window.background" image="wasabi.frame.basetexture" x="0" y="0" w="0" h="0" relatw="1" relath="1" tile="1"/>
  <layer id="window.top" image="wasabi.titlebar.center.active" x="0" y="0" w="0" h="18" relatw="1"/>
  <Wasabi:TitleBar id="wasabi.titlebar" x="22" y="2" w="-44" h="14" relatw="1"/>
  <button id="Close" action="CLOSE" image="wasabi.button.close" downimage="wasabi.button.close.pressed" x="-17" y="3" relatx="1"/>
  <layer id="window.resizer" image="wasabi.frame.resizer" x="-12" y="-12" relatx="1" relaty="1" resize="bottomright"/>
</groupdef>

<groupdef id="wasabi.standardframe.nostatusbar" xuitag="Wasabi:StandardFrame:NoStatus" contentrect="5,20,-10,-25,0,0,1,1">
  <group id="wasabi.frame.layout" x="0" y="0" w="0" h="0" relatw="1" relath="1"/>
</groupdef>

<groupdef id="wasabi.standardframe.statusbar" xuitag="Wasabi:StandardFrame:Status" contentrect="5,20,-10,-40,0,0,1,1">
  <group id="wasabi.frame.layout" x="0" y="0" w="0" h="0" relatw="1" relath="1"/>
  <layer id="status.background" image="wasabi.frame.status" x="5" y="-18" w="-10" h="14" relaty="1" relatw="1"/>
  <LayoutStatus id="layoutstatus" x="8" y="-18" w="-30" h="14" relaty="1" relatw="1"/>
</groupdef>

<groupdef id="wasabi.standardframe.modal" xuitag="Wasabi:StandardFrame:Modal" contentrect="5,20,-10,-25,0,0,1,1">
  <group id="wasabi.frame.layout" x="0" y="0" w="0" h="0" relatw="1" relath="1"/>
</groupdef>

<groupdef id="wasabi.standardframe.static" xuitag="Wasabi:StandardFrame:Static" contentrect="5,20,-10,-25,0,0,1,1">
  <group id="wasabi.frame.layout" x="0" y="0" w="0" h="0" relatw="1" relath="1"/>
</groupdef>

<groupdef id="wasabi.statusbar" default_h="12">
  <text id="status.text" display="songinfo" x="2" y="0" w="-4" h="0" relatw="1" relath="1" fontsize="10" color="wasabi.statusbar.text"/>
</groupdef>

<groupdef id="component.content.group">
  <windowholder id="component.content" hold="@ALL@" fitparent="1"/>
</groupdef>

<groupdef id="wasabi.button.group" xuitag="Wasabi:Button" embed_xui="wasabi.button" h="21">
  <button id="wasabi.button" x="0" y="0" w="0" h="0" relatw="1" relath="1" borders="1"
          image="wasabi.button.normal" hoverimage="wasabi.button.hover" downimage="wasabi.button.pressed"/>
</groupdef>

<groupdef id="wasabi.togglebutton.group" xuitag="Wasabi:ToggleButton" embed_xui="wasabi.button" h="21">
  <togglebutton id="wasabi.button" x="0" y="0" w="0" h="0" relatw="1" relath="1" borders="1"
          image="wasabi.button.normal" hoverimage="wasabi.button.hover" downimage="wasabi.button.pressed" activeimage="wasabi.button.pressed"/>
</groupdef>

<groupdef id="wasabi.text.group" xuitag="Wasabi:Text" embed_xui="wasabi.text">
  <text id="wasabi.text" x="0" y="0" w="0" h="0" relatw="1" relath="1" fontsize="14" color="wasabi.text.color" wrap="1"/>
</groupdef>

<groupdef id="wasabi.hslider.group" xuitag="Wasabi:HSlider" embed_xui="slider" h="15">
  <slider id="slider" x="0" y="0" w="0" h="0" relatw="1" relath="1"
          barleft="wasabi.slider.horizontal.left" barmiddle="wasabi.slider.horizontal.middle" barright="wasabi.slider.horizontal.right"
          thumb="wasabi.slider.horizontal.button" downthumb="wasabi.slider.horizontal.button.pressed"/>
</groupdef>

<groupdef id="wasabi.vslider.group" xuitag="Wasabi:VSlider" embed_xui="slider" w="16">
  <slider id="slider" x="0" y="0" w="0" h="0" relatw="1" relath="1" orientation="vertical"
          barleft="wasabi.slider.vertical.top" barmiddle="wasabi.slider.vertical.middle" barright="wasabi.slider.vertical.bottom"
          thumb="wasabi.slider.vertical.button" downthumb="wasabi.slider.vertical.button.pressed"/>
</groupdef>

<groupdef id="wasabi.checkbox.group" xuitag="Wasabi:CheckBox" embed_xui="checkbox.text" h="16">
  <togglebutton id="checkbox.toggle" x="0" y="2" w="12" h="12" image="wasabi.button.checkbox" activeimage="wasabi.button.checkbox.pressed"/>
  <text id="checkbox.text" x="16" y="0" w="-16" h="0" relatw="1" relath="1" fontsize="11" color="wasabi.text.color"/>
</groupdef>
</WasabiXML>
"##;

fn fill(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Rgba {
    let mut img = Rgba::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            img.data[i..i + 4].copy_from_slice(&f(x, y));
        }
    }
    img
}

fn mix(a: [u8; 4], b: [u8; 4], t: f32) -> [u8; 4] {
    let l = |i: usize| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8;
    [l(0), l(1), l(2), l(3)]
}

/// A round button face with a glyph.
fn round_button(glyph: fn(f32, f32) -> bool, pressed: bool) -> Rgba {
    let size = 13;
    let c = (size as f32 - 1.0) / 2.0;
    fill(size, size, |x, y| {
        let dx = x as f32 - c;
        let dy = y as f32 - c;
        let d = (dx * dx + dy * dy).sqrt();
        if d > c + 0.5 {
            return [0, 0, 0, 0];
        }
        let edge = ((c + 0.5 - d).clamp(0.0, 1.0) * 255.0) as u8;
        let base = if pressed { [70, 76, 92, edge] } else { [52, 56, 68, edge] };
        if glyph(dx, dy) { [230, 232, 240, edge] } else { base }
    })
}

/// A system image by name (`sys:<name>`).
pub fn image(name: &str) -> Option<Rgba> {
    let top = [44, 47, 58, 255];
    let bottom = [28, 30, 38, 255];
    Some(match name {
        "clear" => Rgba::new(1, 1),
        "base" => fill(32, 32, |_, y| mix(top, bottom, y as f32 / 31.0)),
        "title" => fill(8, 18, |_, y| mix([62, 66, 80, 255], [40, 43, 54, 255], y as f32 / 17.0)),
        "title.inactive" => fill(8, 18, |_, y| mix([48, 50, 58, 255], [36, 38, 46, 255], y as f32 / 17.0)),
        "status" => fill(8, 14, |_, _| [20, 22, 28, 255]),
        "close" | "close.down" => round_button(|x, y| (x - y).abs() < 0.9 && x.abs() < 3.2 || (x + y).abs() < 0.9 && x.abs() < 3.2, name.ends_with("down")),
        "minimize" | "minimize.down" => round_button(|x, y| y.abs() < 0.8 && x.abs() < 3.2, name.ends_with("down")),
        "shade" | "shade.down" => round_button(|x, y| (y + 2.0).abs() < 0.8 && x.abs() < 3.2 || (y - 1.0).abs() < 0.8 && x.abs() < 3.2, name.ends_with("down")),
        "button" | "button.hover" | "button.down" => {
            let (a, b) = match name {
                "button.hover" => ([86, 92, 110, 255], [62, 66, 80, 255]),
                "button.down" => ([44, 47, 58, 255], [60, 64, 78, 255]),
                _ => ([72, 77, 94, 255], [52, 56, 68, 255]),
            };
            fill(24, 21, |x, y| {
                if x == 0 || y == 0 || x == 23 || y == 20 {
                    [24, 26, 32, 255]
                } else {
                    mix(a, b, y as f32 / 20.0)
                }
            })
        }
        "check" | "check.on" => fill(12, 12, |x, y| {
            if x == 0 || y == 0 || x == 11 || y == 11 {
                [110, 116, 134, 255]
            } else if name == "check.on" && (3..9).contains(&x) && (3..9).contains(&y) {
                [120, 200, 255, 255]
            } else {
                [26, 28, 34, 255]
            }
        }),
        "track.h" => fill(4, 15, |_, y| if (6..9).contains(&y) { [18, 19, 24, 255] } else { [0, 0, 0, 0] }),
        "track.h.cap" => fill(2, 15, |_, y| if (6..9).contains(&y) { [18, 19, 24, 255] } else { [0, 0, 0, 0] }),
        "track.v" => fill(16, 4, |x, _| if (6..10).contains(&x) { [18, 19, 24, 255] } else { [0, 0, 0, 0] }),
        "track.v.cap" => fill(16, 2, |x, _| if (6..10).contains(&x) { [18, 19, 24, 255] } else { [0, 0, 0, 0] }),
        "thumb" | "thumb.down" => {
            let lit = if name == "thumb" { [200, 206, 220] } else { [140, 200, 255] };
            fill(11, 11, |x, y| {
                let d = ((x as f32 - 5.0).powi(2) + (y as f32 - 5.0).powi(2)).sqrt();
                let a = ((5.6 - d).clamp(0.0, 1.0) * 255.0) as u8;
                [lit[0], lit[1], lit[2], a]
            })
        }
        "resizer" => fill(12, 12, |x, y| {
            if (x + y) >= 12 && (x + y) % 4 == 0 { [120, 126, 144, 255] } else { [0, 0, 0, 0] }
        }),
        _ => return None,
    })
}
