//! The tool's window: the map, on it what the file says of the mesh pointed
//! at, beside it what its colours show, and under them the statements of its
//! sources.

use std::fmt;

use eframe::egui::{
    CentralPanel, Color32, ComboBox, Context, Frame, InnerResponse, Label, Margin, Panel,
    PopupAnchor, Response, Role, ScrollArea, Slider, Tooltip, Ui, ViewportBuilder, Widget,
    WidgetInfo,
};
use eframe::epaint::text::FontPriority;
use eframe::{App, NativeOptions};
use walkers::{HttpTiles, Map, MapMemory, Position, Tiles};

use crate::asset;
use crate::basemap::{self, PaleMap};
use crate::dataset::{self, Dataset};
use crate::font::JapaneseFont;
use crate::half_mesh::HalfMesh;
use crate::layer::MeshLayer;
use crate::legend::Legend;
use crate::multipliers::Multipliers;
use crate::paint::OPENING_OPACITY;
use crate::readout::Readout;
use crate::view::View;

const TITLE: &str = "QOL Reweight";

/// The window's size when it opens, in points.
const SIZE: [f32; 2] = [1280.0, 800.0];

/// What the screen puts before the statement of the data's source, and before
/// that of the base map's.
const DATA_LABEL: &str = asset::text!("data-source-label.txt");
const BASE_MAP_LABEL: &str = asset::text!("base-map-source-label.txt");

/// What the screen puts over the pull-down of what the colours can show.
const SHOWN_LABEL: &str = asset::text!("shown-label.txt");

/// What the screen calls the weighted sum among what the colours can show.
const WEIGHTED_SUM_LABEL: &str = asset::text!("weighted-sum-label.txt");

/// What the screen puts over the multipliers, and on the buttons that set
/// every one of them to 1 and to 0.
const MULTIPLIERS_LABEL: &str = asset::text!("multipliers-label.txt");
const ALL_ONES_LABEL: &str = asset::text!("all-ones-label.txt");
const ALL_ZEROS_LABEL: &str = asset::text!("all-zeros-label.txt");

/// What the screen puts over the slider that sets how much of the base map
/// the meshes cover.
const OPACITY_LABEL: &str = asset::text!("opacity-label.txt");

/// What the map is called to whoever has the screen read out.
const MAP_LABEL: &str = asset::text!("map-label.txt");

/// How wide the panel with the legend and that pull-down is, in points.
const CHOICES_WIDTH: f32 = 240.0;

/// How high the pull-down opens at most, in points: some twenty choices,
/// past which it scrolls.
const CHOICES_HEIGHT: f32 = 500.0;

/// The space above the legend and under it, in points.
const CHOICES_SPACE: f32 = 8.0;

/// How wide the readout is, in points: its labels, and on a line ten
/// characters of a municipality's name, or fourteen digits of a value with
/// its sign and its point.
const READOUT_WIDTH: f32 = 240.0;

/// How far from the pointer the readout is, in points.
const READOUT_GAP: f32 = 12.0;

/// The space around the statements of the sources, in points: as much above
/// the first and below the last as there is between the two.
const SOURCES_MARGIN: Margin = Margin::symmetric(8, 10);

/// What the colours show.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shown {
    /// Each mesh's weighted sum.
    WeightedSum,
    /// The total the file publishes.
    Total,
    /// The indicator at this place among the dataset's.
    Indicator(usize),
}

impl Shown {
    /// Whether a multiplier can be set: only where the weighted sum is shown.
    fn lets_multipliers_be_set(self) -> bool {
        self == Self::WeightedSum
    }
}

pub(crate) struct Window {
    dataset: Dataset,
    /// The multiplier of each indicator of the dataset: 1, until it is set.
    multipliers: Multipliers,
    /// Each mesh's weighted sum under those multipliers.
    sums: Vec<f64>,
    /// What the colours show: the weighted sum, until something else is
    /// chosen.
    shown: Shown,
    /// Where the map is centred until its user moves it.
    centre: Position,
    /// The base map's tiles, or none where nothing may be fetched.
    tiles: Option<HttpTiles>,
    memory: MapMemory,
    layer: MeshLayer,
    /// How much of the base map the meshes cover, of 255.
    opacity: u8,
}

impl Window {
    /// Opens the window on `dataset`, and returns when it is closed.
    pub(crate) fn open(dataset: Dataset, font: JapaneseFont) -> eframe::Result {
        let options = NativeOptions {
            viewport: ViewportBuilder::default().with_inner_size(SIZE),
            ..NativeOptions::default()
        };
        eframe::run_native(
            TITLE,
            options,
            Box::new(move |creation| {
                let context = &creation.egui_ctx;
                let tiles = HttpTiles::new(PaleMap, context.clone());
                Ok(Box::new(Self::new(context, font, dataset, Some(tiles))))
            }),
        )
    }

    /// The window as it opens in `context`: `font` draws its Japanese text, and
    /// its map is centred on the meshes of `dataset`, each drawn in the
    /// colour of its weighted sum with every multiplier at 1.
    fn new(
        context: &Context,
        font: JapaneseFont,
        dataset: Dataset,
        tiles: Option<HttpTiles>,
    ) -> Self {
        context.add_font(font.into_insert(FontPriority::Highest));
        let view = View::of(dataset.extent());
        let mut memory = MapMemory::default();
        memory
            .set_zoom(view.zoom())
            .expect("the opening zoom level is one the map has");
        let multipliers = Multipliers::ones_for(&dataset);
        let sums = multipliers.weighted_sums(&dataset);
        let opacity = OPENING_OPACITY;
        let layer = MeshLayer::showing(dataset.meshes(), &sums, opacity);
        Self {
            dataset,
            multipliers,
            sums,
            shown: Shown::WeightedSum,
            centre: view.centre(),
            tiles,
            memory,
            layer,
            opacity,
        }
    }

    /// The map, with the statements of its sources: no frame has the one
    /// without the others. Beside the map, what its colours show, and beside
    /// the pointer, what the file says of the mesh it is on.
    fn show(&mut self, ui: &mut Ui) {
        Panel::bottom("sources")
            .frame(Frame::side_top_panel(ui.style()).inner_margin(SOURCES_MARGIN))
            .show(ui, Self::state_the_sources);
        Panel::left("shown")
            .resizable(false)
            .default_size(CHOICES_WIDTH)
            .show(ui, |ui| {
                self.choose_what_is_shown(ui);
                ui.add_space(CHOICES_SPACE);
                self.set_the_multipliers(ui);
            });
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ui, |ui| self.show_the_map(ui));
    }

    /// The map, and beside the pointer what the file says of the mesh it is
    /// on, where it is on one.
    fn show_the_map(&mut self, ui: &mut Ui) {
        let map = self.draw_the_map(ui);
        map.response
            .widget_info(|| WidgetInfo::labeled(Role::Image, true, MAP_LABEL));
        let pointed = map
            .inner
            .and_then(|pointer| HalfMesh::holding(pointer.y(), pointer.x()))
            .and_then(|square| self.dataset.mesh_at(square));
        if let Some(pointed) = pointed {
            self.read_out(ui, &map.response, pointed);
        }
    }

    /// The base map with the meshes on it, and with it the place on the
    /// ground the pointer is over, or none where the pointer is off the map.
    fn draw_the_map(&mut self, ui: &mut Ui) -> InnerResponse<Option<Position>> {
        let tiles = self.tiles.as_mut().map(|tiles| -> &mut dyn Tiles { tiles });
        let layer = &self.layer;
        Map::new(tiles, &mut self.memory, self.centre).show(ui, |ui, map, projector, _| {
            ui.painter().add(layer.shape(projector));
            // A map being dragged counts as pointed at wherever the pointer
            // has gone, so the pointer's place is asked for as well.
            let pointer = map.hover_pos().filter(|at| map.rect.contains(*at))?;
            Some(projector.unproject(pointer.to_vec2()))
        })
    }

    /// Beside the pointer on `map`, what is read out of the mesh at `pointed`
    /// among the dataset's.
    fn read_out(&self, ui: &Ui, map: &Response, pointed: usize) {
        Tooltip::always_open(ui.ctx().clone(), map.layer_id, map.id, PopupAnchor::Pointer)
            .gap(READOUT_GAP)
            .show(|ui| {
                // As wide for every mesh, so it does not change sides or
                // wrap anew from one mesh to the next.
                ui.set_width(READOUT_WIDTH);
                ui.add(self.readout(pointed))
            });
    }

    /// What is read out of the mesh at `pointed` among the dataset's: its
    /// value is the one the colours show.
    fn readout(&self, pointed: usize) -> Readout<'_> {
        let mesh = &self.dataset.meshes()[pointed];
        let value = self.values()[pointed];
        match self.shown {
            Shown::WeightedSum => Readout::summed(mesh, value),
            Shown::Total | Shown::Indicator(_) => Readout::published(mesh, value),
        }
    }

    /// The value the colours show for each mesh, in the order of the
    /// dataset's meshes.
    fn values(&self) -> &[f64] {
        match self.shown {
            Shown::WeightedSum => &self.sums,
            Shown::Total => self.dataset.total().values(),
            Shown::Indicator(at) => self.dataset.indicators()[at].values(),
        }
    }

    /// The legend of what is shown, under it the pull-down to choose it
    /// from, and under that the slider for how much of the base map the
    /// meshes cover. A choice colours the meshes anew, and so does a move of
    /// the slider.
    fn choose_what_is_shown(&mut self, ui: &mut Ui) {
        ui.add_space(CHOICES_SPACE);
        ui.add(Legend::of(self.layer.paint()));
        ui.add_space(CHOICES_SPACE);
        let chosen = self.choose_from_the_pull_down(ui);
        ui.add_space(CHOICES_SPACE);
        let opacity = self.slide_the_opacity(ui);
        if chosen != self.shown || opacity != self.opacity {
            self.shown = chosen;
            self.opacity = opacity;
            self.colour_the_meshes();
        }
    }

    /// The pull-down under its heading, and what is chosen in it: the
    /// weighted sum, then the total and each indicator of the file.
    fn choose_from_the_pull_down(&self, ui: &mut Ui) -> Shown {
        let heading = ui.strong(SHOWN_LABEL);
        let total = self.dataset.total();
        let indicators = self.dataset.indicators();
        let mut chosen = self.shown;
        let name = match chosen {
            Shown::WeightedSum => WEIGHTED_SUM_LABEL,
            Shown::Total => total.name(),
            Shown::Indicator(at) => indicators[at].name(),
        };
        // Closed, it takes one line whatever the file holds, and a name too
        // long for that line is cut short.
        ComboBox::from_id_salt("shown")
            .selected_text(name)
            .width(ui.available_width())
            .height(CHOICES_HEIGHT)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, Shown::WeightedSum, WEIGHTED_SUM_LABEL);
                ui.selectable_value(&mut chosen, Shown::Total, total.name());
                for (at, indicator) in indicators.iter().enumerate() {
                    ui.selectable_value(&mut chosen, Shown::Indicator(at), indicator.name());
                }
            })
            .response
            .labelled_by(heading.id);
        chosen
    }

    /// The slider under its heading, and how much of the base map it has the
    /// meshes cover, from none of it to all.
    fn slide_the_opacity(&self, ui: &mut Ui) -> u8 {
        let heading = ui.strong(OPACITY_LABEL);
        let mut opacity = self.opacity;
        ui.spacing_mut().slider_width = ui.available_width();
        ui.add(Slider::new(&mut opacity, 0..=u8::MAX).show_value(false))
            .labelled_by(heading.id);
        opacity
    }

    /// Gives each mesh the colour of the value shown for it, over as much of
    /// the base map as the meshes cover.
    fn colour_the_meshes(&mut self) {
        self.layer = MeshLayer::showing(self.dataset.meshes(), self.values(), self.opacity);
    }

    /// The two buttons, and under them each indicator's name over a slider
    /// with a number field, in a list that takes the room that is left and
    /// scrolls by itself. A multiplier set colours the meshes anew where the
    /// weighted sum is shown, and none can be set where it is not.
    fn set_the_multipliers(&mut self, ui: &mut Ui) {
        let before = self.multipliers.clone();
        ui.add_enabled_ui(self.shown.lets_multipliers_be_set(), |ui| {
            self.set_every_multiplier(ui);
        });
        ui.add_space(CHOICES_SPACE);
        ScrollArea::vertical().show(ui, |ui| self.set_each_multiplier(ui));
        if self.multipliers != before {
            self.sums = self.multipliers.weighted_sums(&self.dataset);
            self.colour_the_meshes();
        }
    }

    /// The multipliers' heading, and the buttons that set every one of them
    /// to 1 and to 0.
    fn set_every_multiplier(&mut self, ui: &mut Ui) {
        ui.strong(MULTIPLIERS_LABEL);
        ui.horizontal(|ui| {
            if ui.button(ALL_ONES_LABEL).clicked() {
                self.multipliers = Multipliers::ones_for(&self.dataset);
            }
            if ui.button(ALL_ZEROS_LABEL).clicked() {
                self.multipliers = Multipliers::zeros_for(&self.dataset);
            }
        });
    }

    /// Each indicator's name over its slider. Where the multipliers are not
    /// settable the sliders take nothing, and the list still scrolls.
    fn set_each_multiplier(&mut self, ui: &mut Ui) {
        if !self.shown.lets_multipliers_be_set() {
            ui.disable();
        }
        // The slider and its field share the line.
        let (_, most) = Multipliers::RANGE.into_inner();
        let field = Written(most).field_width(ui) + ui.spacing().item_spacing.x;
        ui.spacing_mut().slider_width = ui.available_width() - field;
        for at in 0..self.dataset.indicators().len() {
            // A name too long for its line is cut short.
            let name = ui.add(Label::new(self.dataset.indicators()[at].name()).truncate());
            let mut multiplier = self.multipliers.each()[at];
            ui.add(MultiplierSlider {
                multiplier: &mut multiplier,
            })
            .labelled_by(name.id);
            self.multipliers.set(at, multiplier);
        }
    }

    /// Each statement after a label that says what it is the source of.
    fn state_the_sources(ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(DATA_LABEL);
            ui.label(dataset::SOURCE);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(BASE_MAP_LABEL);
            ui.hyperlink_to(basemap::SOURCE, basemap::TILE_LIST);
            ui.small(basemap::SHORELINE_CREDIT);
        });
    }
}

/// A slider with a number field for one multiplier, which it sets. The
/// slider runs over the multiplier plus [`SHIFT`], from 1 to 11, whose
/// logarithm has a place for a multiplier of 0, and the field writes and
/// reads the multiplier itself.
struct MultiplierSlider<'a> {
    multiplier: &'a mut f64,
}

/// What the slider adds to a multiplier to run over it on a logarithmic
/// scale.
const SHIFT: f64 = 1.0;

impl Widget for MultiplierSlider<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let (least, most) = Multipliers::RANGE.into_inner();
        let mut shifted = *self.multiplier + SHIFT;
        let response = ui.add(
            Slider::new(&mut shifted, least + SHIFT..=most + SHIFT)
                .logarithmic(true)
                .step_by(Multipliers::STEP)
                .custom_formatter(|shifted, _| Written(shifted - SHIFT).to_string())
                .custom_parser(|typed| Some(typed.trim().parse::<f64>().ok()? + SHIFT)),
        );
        *self.multiplier = shifted - SHIFT;
        response
    }
}

/// A multiplier as its number field writes it: to
/// [`Multipliers::DECIMALS`] figures after the point.
struct Written(f64);

impl Written {
    /// How wide a number field is that shows this: the text inside the
    /// padding egui gives a button, and no narrower than egui makes any
    /// field. Written for the top of the range, it is the field at its
    /// widest; a field wider than the room left for it would widen the
    /// panel, and the panel would keep that width.
    fn field_width(&self, ui: &Ui) -> f32 {
        let font = ui.style().drag_value_text_style.resolve(ui.style());
        let text = ui
            .painter()
            .layout_no_wrap(self.to_string(), font, Color32::PLACEHOLDER);
        let padded = text.size().x + 2.0 * ui.spacing().button_padding.x;
        padded.max(ui.spacing().interact_size.x)
    }
}

impl fmt::Display for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.*}", Multipliers::DECIMALS, self.0)
    }
}

impl App for Window {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

/// These drive the window without showing it, on macOS alone: elsewhere the
/// tool has no font to state the sources in, and shows no map.
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use eframe::egui::accesskit::Role;
    use eframe::egui::{Color32, FontFamily, FontId, Key, OutputCommand, Pos2, Rect, Shape};
    use eframe::epaint::Vertex;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT as _, Queryable as _, by};

    use std::collections::{HashMap, HashSet};
    use std::fmt::Write as _;
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use walkers::sources::{Attribution, TileSource};
    use walkers::{MercatorProjection, Projector, TileId, lat_lon};

    use super::*;
    use crate::dataset::{Mesh, Series};
    use crate::readout::{CODE_LABEL, MUNICIPALITY_LABEL, VALUE_LABEL};
    use crate::test_support::{city_of, dataset_of, real_files};

    /// The meshes of the file the window is opened on.
    const MESHES: [&str; 3] = ["543823431", "543823432", "543823434"];

    /// What the file publishes for those meshes, in its order: the total
    /// comes last, and falls where one indicator rises.
    const FILE: [(&str, &str, &[f64]); 3] = [
        ("A01", "Stations", &[0.25, 0.25, 0.25]),
        ("B02", "Floods", &[-3.0, 0.0, 3.0]),
        ("QOL", "Total", &[2.0, 0.5, -1.0]),
    ];

    /// The window as the tool makes it, but for its tiles: it has none, so
    /// nothing is fetched. A harness has no context to make the window in
    /// until it is itself made, so it starts without one.
    fn window() -> Harness<'static, Option<Window>> {
        window_on(dataset_of(&MESHES, &FILE))
    }

    /// The same, opened on `dataset`.
    fn window_on(dataset: Dataset) -> Harness<'static, Option<Window>> {
        window_with(dataset, |_| None)
    }

    /// The window opened on `dataset`, with the tiles `tiles` makes in its
    /// context.
    fn window_with(
        dataset: Dataset,
        tiles: impl FnOnce(&Context) -> Option<HttpTiles>,
    ) -> Harness<'static, Option<Window>> {
        let show = |ui: &mut Ui, window: &mut Option<Window>| {
            if let Some(window) = window {
                window.show(ui);
            }
        };
        let mut harness = Harness::new_ui_state(show, None);
        let font = JapaneseFont::installed().expect("macOS has the font");
        let tiles = tiles(&harness.ctx);
        let window = Window::new(&harness.ctx, font, dataset, tiles);
        *harness.state_mut() = Some(window);
        // The harness took its size from a frame with no window in it.
        harness.fit_contents();
        harness.run();
        harness
    }

    /// Where the map is in the window.
    fn map_rect(window: &Harness<'_, Option<Window>>) -> Rect {
        window.get_by_role_and_label(Role::Image, MAP_LABEL).rect()
    }

    /// Each drawing of the window's meshes, with the map at `map`: the
    /// rectangle it is clipped to, each corner of each square with its
    /// colour, and whether it is the very shape the window's layer makes
    /// where a map there places it. A drawing is told by having the layer's
    /// colours corner for corner, wherever it is, as the legend's bar and
    /// the shade at the end of a list that scrolls, triangles too, have
    /// not. The layer and the map's memory are read after the frame and are
    /// what it drew with: the window colours the meshes before it draws the
    /// map, and the map moves before it draws.
    fn drawings_of_the_meshes(
        window: &Harness<'_, Option<Window>>,
        map: Rect,
    ) -> Vec<(Rect, Vec<Vertex>, bool)> {
        let state = window.state().as_ref().expect("the harness has the window");
        let projector = Projector::new(map, &MercatorProjection, &state.memory, state.centre);
        let expected = state.layer.shape(&projector);
        let Shape::Mesh(placed) = &expected else {
            panic!("the layer is not drawn as triangles");
        };
        let colours = |corners: &[Vertex]| corners.iter().map(|corner| corner.color).collect();
        let layers: Vec<Color32> = colours(&placed.vertices);
        let drawings = window.output().shapes.iter().filter_map(|clipped| {
            let Shape::Mesh(triangles) = &clipped.shape else {
                return None;
            };
            let corners = &triangles.vertices;
            (colours(corners) == layers).then(|| {
                (
                    clipped.clip_rect,
                    corners.clone(),
                    clipped.shape == expected,
                )
            })
        });
        drawings.collect()
    }

    /// What the window draws of the meshes: each corner of each square with
    /// its colour. They are drawn once, on the map alone and cut off where
    /// it ends.
    fn meshes_drawn(window: &Harness<'_, Option<Window>>) -> Vec<Vertex> {
        let map = map_rect(window);
        let drawn = drawings_of_the_meshes(window, map);
        let [(clip, corners, in_place)] = drawn.as_slice() else {
            panic!("the window draws the meshes {} times", drawn.len());
        };
        assert!(in_place, "the meshes are not where the map places them");
        assert!(map.contains_rect(*clip), "{clip:?} in {map:?}");
        corners.clone()
    }

    /// The legend's bar as the window draws it, four corners a rectangle:
    /// the one shape of triangles that is not the meshes, in a window whose
    /// list of multipliers has no need to scroll.
    fn bar_drawn(window: &Harness<'_, Option<Window>>) -> Vec<Vertex> {
        let meshes = meshes_drawn(window);
        let bars: Vec<_> = window
            .output()
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Mesh(triangles) if triangles.vertices != meshes => {
                    Some(triangles.vertices.clone())
                }
                _ => None,
            })
            .collect();
        let [bar] = bars.as_slice() else {
            panic!("the window draws {} bars of colours", bars.len());
        };
        bar.clone()
    }

    /// The meshes lie where the view the map opens with puts their extent.
    #[test]
    fn the_map_opens_centred_on_the_meshes() {
        let window = window();
        let (map, corners) = (map_rect(&window), meshes_drawn(&window));
        let places: Vec<_> = corners.iter().map(|corner| corner.pos).collect();
        let squares = Rect::from_points(&places);

        let extent = dataset_of(&MESHES, &FILE).extent();
        let view = View::of(extent);
        let mut memory = MapMemory::default();
        memory.set_zoom(view.zoom()).unwrap();
        let projector = Projector::new(map, &MercatorProjection, &memory, view.centre());
        let south_west = projector.project(lat_lon(extent.south(), extent.west()));
        let north_east = projector.project(lat_lon(extent.north(), extent.east()));
        let expected = Rect::from_two_pos(south_west.to_pos2(), north_east.to_pos2());

        assert!(map.contains_rect(squares), "{squares:?} in {map:?}");
        assert!(
            (squares.center() - map.center()).length() < 0.5,
            "{squares:?}"
        );
        assert!(
            (squares.min - expected.min).length() < 0.5
                && (squares.max - expected.max).length() < 0.5,
            "{squares:?} against {expected:?}"
        );
    }

    /// A tile server on this machine that answers no call. It holds each call
    /// open until `hang_up`, and hangs up on every call after that at once.
    /// The tool has no other address to ask for a tile.
    struct DeadServer {
        port: u16,
        /// The calls held open, `None` once the server has hung up.
        held: Arc<Mutex<Option<Vec<TcpStream>>>>,
    }

    impl DeadServer {
        fn start() -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
            let port = listener.local_addr().expect("the port bound").port();
            let held = Arc::new(Mutex::new(Some(Vec::new())));
            let holding = Arc::clone(&held);
            thread::spawn(move || {
                for call in listener.incoming().flatten() {
                    if let Some(calls) = holding.lock().expect("not poisoned").as_mut() {
                        calls.push(call);
                    }
                }
            });
            Self { port, held }
        }

        /// Hangs up on the calls held open and on every later one.
        fn hang_up(&self) {
            self.held.lock().expect("not poisoned").take();
        }
    }

    /// The tiles of a server at `port` on this machine.
    struct TilesAt {
        port: u16,
    }

    impl TileSource for TilesAt {
        fn tile_url(&self, tile: TileId) -> String {
            let Self { port } = self;
            format!(
                "http://127.0.0.1:{port}/{}/{}/{}.png",
                tile.zoom, tile.x, tile.y
            )
        }

        fn attribution(&self) -> Attribution {
            PaleMap.attribution()
        }
    }

    /// The map asks the server for tiles and gets none, and the meshes and
    /// the statements of the sources are on screen all the same, in the
    /// frames before the server hangs up and in those after.
    #[test]
    fn without_the_base_map_the_meshes_are_drawn_all_the_same() {
        let server = DeadServer::start();
        let port = server.port;
        // The server holds the calls open until the window has settled: the
        // map asks for a frame for each tile that did not come, and that many
        // frames, arriving while the harness waits for the window to settle,
        // would be more than it waits for.
        let mut window = window_with(dataset_of(&MESHES, &FILE), |context| {
            Some(HttpTiles::new(TilesAt { port }, context.clone()))
        });
        let at_first = meshes_drawn(&window);
        server.hang_up();

        // Once the window has settled, nothing but a tile that did not come
        // asks for a frame, so the map has heard of one when a frame is asked
        // for; it is then given frames until it asks for none.
        let hung_up = Instant::now();
        while !window.ctx.has_requested_repaint() {
            assert!(
                hung_up.elapsed() < Duration::from_secs(10),
                "the map heard of no tile that did not come"
            );
            thread::sleep(Duration::from_millis(20));
        }
        while window.ctx.has_requested_repaint() {
            assert!(
                hung_up.elapsed() < Duration::from_secs(10),
                "the map went on asking for frames"
            );
            window.step();
            thread::sleep(Duration::from_millis(20));
        }

        assert_eq!(meshes_drawn(&window), at_first);
        assert_eq!(ends(&window), ["red", "blue"]);
        window.get_by_label(dataset::SOURCE);
        window.get_by_label(basemap::SOURCE);
    }

    /// Which end of the scale the first mesh and the last are drawn at:
    /// each has the value furthest from zero one way.
    fn ends(window: &Harness<'_, Option<Window>>) -> [&'static str; 2] {
        let corners = meshes_drawn(window);
        [0, corners.len() - 4].map(|corner| {
            let colour = corners[corner].color;
            if colour.r() > colour.b() + 30 {
                "red"
            } else if colour.b() > colour.r() + 30 {
                "blue"
            } else {
                "neither"
            }
        })
    }

    /// The window opened on a file whose indicators add up to sums that
    /// fall from above zero to below it, as neither indicator does, and
    /// whose total is something else again. The figures are ones a binary
    /// fraction only comes near, so adding them leaves more figures than
    /// they have.
    fn window_of_sums() -> Harness<'static, Option<Window>> {
        let file: [(&str, &str, &[f64]); 3] = [
            ("A01", "Stations", &[0.1, 0.2, -0.4]),
            ("B02", "Floods", &[0.7, 0.1, -0.4]),
            ("QOL", "Total", &[5.0, 5.0, 5.0]),
        ];
        window_on(dataset_of(&MESHES, &file))
    }

    /// With every multiplier at 1 a mesh's weighted sum is the sum of its
    /// indicators, which the window opens on: the colours, the legend, and
    /// what the pull-down names are the sum's and not the total's.
    #[test]
    fn the_window_opens_on_the_weighted_sum_of_the_indicators() {
        let window = window_of_sums();
        assert_eq!(ends(&window), ["blue", "red"]);
        window.get_by_label("+0.8");
        window.get_by_label("-0.8");
        let shown = window.get_by_role(Role::ComboBox).accesskit_node().value();
        assert_eq!(shown.as_deref(), Some(WEIGHTED_SUM_LABEL));
    }

    /// The second mesh's sum, which adding leaves a little over three
    /// tenths: it is read out to ten figures, where it is three tenths.
    #[test]
    fn a_weighted_sum_is_read_out_to_ten_figures() {
        let mut window = window_of_sums();
        let added = (0.2_f64 + 0.1).to_string();
        assert_ne!(added, "0.3");
        point_at(&mut window, 1);
        window.get_by_label(MESHES[1]);
        window.get_by_label("0.3");
        assert!(window.query_by_label(&added).is_none());
    }

    /// The published total is read out as the file writes it, which is not
    /// the sum of that file's indicators.
    #[test]
    fn choosing_the_total_shows_what_the_file_publishes() {
        let mut window = window_of_sums();
        choose(&mut window, "Total");
        window.get_by_label("+5");
        point_at(&mut window, 1);
        window.get_by_label("5");
        assert!(window.query_by_label("0.3").is_none());
    }

    /// The weighted sum is chosen again from the list, after the total.
    #[test]
    fn choosing_the_weighted_sum_again_brings_its_colours_back() {
        let mut window = window_of_sums();
        choose(&mut window, "Total");
        assert!(window.query_by_label("+0.8").is_none());

        choose(&mut window, WEIGHTED_SUM_LABEL);
        assert_eq!(ends(&window), ["blue", "red"]);
        window.get_by_label("+0.8");
        let shown = window.get_by_role(Role::ComboBox).accesskit_node().value();
        assert_eq!(shown.as_deref(), Some(WEIGHTED_SUM_LABEL));
        point_at(&mut window, 1);
        window.get_by_label("0.3");
    }

    /// Where the slider of the indicator at `at` among the file's is: the
    /// panel's first slider is the opacity's.
    fn multiplier_slider(window: &Harness<'_, Option<Window>>, at: usize) -> Rect {
        let slider = window.query_all_by_role(Role::Slider).nth(at + 1);
        slider.expect("the indicator has a slider").rect()
    }

    /// The multiplier the number field of the indicator at `at` shows.
    fn multiplier(window: &Harness<'_, Option<Window>>, at: usize) -> f64 {
        let field = window.query_all_by_role(Role::SpinButton).nth(at);
        let shown = field.expect("the indicator has a field");
        let shown = shown.accesskit_node().value().expect("the field's number");
        shown.parse().expect("a number")
    }

    /// Presses and lets go on the slider of the indicator at `at`, `along`
    /// of the way from its left end to its right.
    fn slide_multiplier_to(window: &mut Harness<'_, Option<Window>>, at: usize, along: f32) {
        let slider = multiplier_slider(window, at);
        press_along(window, slider, along);
    }

    /// Types `number` into the number field of the indicator at `at`.
    fn type_multiplier(window: &mut Harness<'_, Option<Window>>, at: usize, number: &str) {
        let field = |window: &Harness<'_, Option<Window>>| {
            let field = window.query_all_by_role(Role::SpinButton).nth(at);
            field.expect("the indicator has a field").rect()
        };
        window.hover_at(field(window).center());
        window.run();
        let click = field(window).center();
        window.drag_at(click);
        window.drop_at(click);
        window.run();
        let editing = window.query_all_by_role(Role::SpinButton).nth(at);
        editing.expect("the field is there").type_text(number);
        window.run();
        window.key_press(Key::Enter);
        window.run();
    }

    /// Where the handle of the slider of the indicator at `at` is drawn:
    /// the one narrow rectangle within the slider.
    fn handle(window: &Harness<'_, Option<Window>>, at: usize) -> Rect {
        let slider = multiplier_slider(window, at);
        let handles: Vec<_> = window
            .output()
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Rect(drawn) => Some(drawn.rect),
                _ => None,
            })
            .filter(|drawn| slider.expand(1.0).contains_rect(*drawn))
            .filter(|drawn| drawn.width() < slider.width() / 4.0)
            .collect();
        let [handle] = handles.as_slice() else {
            panic!("the slider draws {} handles", handles.len());
        };
        *handle
    }

    /// The sums of [`window_of_sums`] are 0.8, 0.3 and -0.8. A multiplier
    /// set by a slider, by a number typed, and by each button colours the
    /// meshes anew and changes the legend, and a mesh pointed at afterwards
    /// has its sum under the new multipliers read out to ten figures.
    #[test]
    fn setting_a_multiplier_colours_the_meshes_by_the_new_weighted_sums() {
        let mut window = window_of_sums();
        assert_eq!([multiplier(&window, 0), multiplier(&window, 1)], [1.0; 2]);
        let at_first = meshes_drawn(&window);

        // Ten times the first indicator: 1.7, 2.1 and -4.4.
        slide_multiplier_to(&mut window, 0, 1.0);
        assert_eq!(multiplier(&window, 0), 10.0);
        let by_slider = meshes_drawn(&window);
        assert_ne!(by_slider, at_first);
        window.get_by_label("+4.4");
        point_at(&mut window, 1);
        window.get_by_label("2.1");

        // The first at 1 again and eleven tenths of the second: 0.87, 0.31
        // and -0.84, the second of which adding leaves a little over.
        type_multiplier(&mut window, 0, "1");
        type_multiplier(&mut window, 1, "1.1");
        assert_eq!([multiplier(&window, 0), multiplier(&window, 1)], [1.0, 1.1]);
        let added = (0.2_f64 + 0.1 * 1.1).to_string();
        assert_ne!(added, "0.31");
        assert_ne!(meshes_drawn(&window), by_slider);
        window.get_by_label("+0.87");
        point_at(&mut window, 1);
        window.get_by_label("0.31");
        assert!(window.query_by_label(&added).is_none());

        window.get_by_label(ALL_ZEROS_LABEL).click();
        window.run();
        assert_eq!([multiplier(&window, 0), multiplier(&window, 1)], [0.0; 2]);
        assert_eq!(ends(&window), ["neither", "neither"]);
        window.get_by_label("+0");
        point_at(&mut window, 1);
        window.get_by_label(MESHES[1]);
        assert!(window.query_by_label("0.31").is_none());

        window.get_by_label(ALL_ONES_LABEL).click();
        window.run();
        assert_eq!([multiplier(&window, 0), multiplier(&window, 1)], [1.0; 2]);
        assert_eq!(meshes_drawn(&window), at_first);
        window.get_by_label("+0.8");
        point_at(&mut window, 1);
        window.get_by_label("0.3");
    }

    /// A slider is 0 at its left end and 10 at its right end, and stops at
    /// tenths between. Its handle for a tenth is to the right of where it
    /// is for 0, and further from it than its handle for two tenths is from
    /// that for one, as a slider with every tenth as far apart would not
    /// have it. A number typed beyond the range becomes the nearest end.
    #[test]
    fn a_multipliers_slider_runs_from_0_to_10_by_tenths() {
        let mut window = window_of_sums();
        slide_multiplier_to(&mut window, 0, 0.0);
        assert_eq!(multiplier(&window, 0), 0.0);
        let at_zero = handle(&window, 0);
        slide_multiplier_to(&mut window, 0, 1.0);
        assert_eq!(multiplier(&window, 0), 10.0);

        for along in [0.1, 0.2, 0.3, 0.4, 0.6, 0.7, 0.8, 0.9] {
            slide_multiplier_to(&mut window, 0, along);
            let tenths = multiplier(&window, 0) * 10.0;
            assert!((tenths - tenths.round()).abs() < 1e-9, "{along}: {tenths}");
            assert!(0.0 < tenths && tenths < 100.0, "{along}: {tenths}");
        }

        type_multiplier(&mut window, 0, "0.1");
        assert_eq!(multiplier(&window, 0), 0.1);
        let at_a_tenth = handle(&window, 0);
        type_multiplier(&mut window, 0, "0.2");
        let at_two_tenths = handle(&window, 0);
        let first_step = at_a_tenth.left() - at_zero.left();
        let second_step = at_two_tenths.left() - at_a_tenth.left();
        assert!(
            0.0 < second_step && second_step < first_step,
            "{at_zero:?} {at_a_tenth:?} {at_two_tenths:?}"
        );

        type_multiplier(&mut window, 0, "25");
        assert_eq!(multiplier(&window, 0), 10.0);
        type_multiplier(&mut window, 0, "-3");
        assert_eq!(multiplier(&window, 0), 0.0);
        // The other indicator's multiplier is as it was.
        assert_eq!(multiplier(&window, 1), 1.0);
    }

    /// With the total or an indicator chosen, the sliders, the fields, and the buttons take
    /// nothing and the map stays as it is. The multipliers keep what they
    /// had, and the weighted sum has them when it is chosen again.
    #[test]
    fn the_multipliers_cannot_be_set_while_the_weighted_sum_is_not_shown() {
        let mut window = window_of_sums();
        slide_multiplier_to(&mut window, 0, 1.0);
        let disabled = |window: &Harness<'_, Option<Window>>| {
            let sliders = window.query_all_by_role(Role::Slider).skip(1);
            let fields = window.query_all_by_role(Role::SpinButton);
            let buttons = [ALL_ONES_LABEL, ALL_ZEROS_LABEL].map(|label| window.get_by_label(label));
            sliders
                .chain(fields)
                .chain(buttons)
                .map(|control| control.accesskit_node().is_disabled())
                .collect::<Vec<_>>()
        };
        for published in ["Total", "Floods"] {
            choose(&mut window, published);
            let shown = meshes_drawn(&window);
            assert_eq!(disabled(&window), [true; 6], "{published}");

            slide_multiplier_to(&mut window, 1, 0.0);
            type_multiplier(&mut window, 1, "5");
            for label in [ALL_ONES_LABEL, ALL_ZEROS_LABEL] {
                window.get_by_label(label).click();
                window.run();
            }
            assert_eq!(
                [multiplier(&window, 0), multiplier(&window, 1)],
                [10.0, 1.0],
                "{published}"
            );
            assert_eq!(meshes_drawn(&window), shown, "{published}");
        }

        choose(&mut window, WEIGHTED_SUM_LABEL);
        assert_eq!(disabled(&window), [false; 6]);
        window.get_by_label("+4.4");
        point_at(&mut window, 1);
        window.get_by_label("2.1");
    }

    /// Where the tool drew the map in the window these tests open, at the
    /// commit phase 02 started from: read off a run of that commit's tests.
    const MAP_BEFORE: Rect = Rect::from_min_max(
        eframe::egui::pos2(248.0, 8.0),
        eframe::egui::pos2(792.0, 514.0),
    );

    /// A file of two indicators, and one of many more than the list has room
    /// for, whose names are far longer than the panel is wide: the map is
    /// where it was before the panel had the multipliers. The last
    /// indicator's slider is scrolled to and moved, and the legend, the
    /// pull-down, and the buttons stay where they were meanwhile.
    #[test]
    fn the_multipliers_leave_the_map_where_it_was_and_scroll_by_themselves() {
        assert_eq!(map_rect(&window()), MAP_BEFORE);

        let same: &[f64] = &[0.25, 0.25, 0.25];
        let long = " with a name that goes on".repeat(5);
        let many: Vec<(String, String)> = (0..40)
            .map(|at| (format!("X{at:02}"), format!("Indicator {at}{long}")))
            .collect();
        let mut file: Vec<(&str, &str, &[f64])> = many
            .iter()
            .map(|(code, name)| (code.as_str(), name.as_str(), same))
            .collect();
        file.push(("Y00", "The last", &[3.0, 0.0, -3.0]));
        file.push(("QOL", "Total", &[2.0, 0.5, -1.0]));
        let mut window = window_on(dataset_of(&MESHES, &file));
        let (map, at_first) = (map_rect(&window), meshes_drawn(&window));
        assert_eq!(map, MAP_BEFORE);

        let above = |window: &Harness<'_, Option<Window>>| {
            let buttons = [ALL_ONES_LABEL, ALL_ZEROS_LABEL].map(|label| window.get_by_label(label));
            let mut above = vec![
                window.get_by_label("0").rect(),
                window.get_by_role(Role::ComboBox).rect(),
                opacity_slider(window),
            ];
            above.extend(buttons.map(|button| button.rect()));
            above
        };
        let before = above(&window);
        let last = many.len();
        // A name too long for its line is cut short and takes the one line.
        // The name is the slider's label too, so the query takes in labels.
        let line = |name: &str| {
            let mut named = window.query_all(by().label(name).role(Role::Label).include_labels());
            named.next().expect("the list names the indicator").rect()
        };
        let (long, short) = (line(&many[0].1), line("The last"));
        assert_eq!(long.height(), short.height());
        assert!(long.right() <= map.left(), "{long:?} beside {map:?}");
        assert!(
            multiplier_slider(&window, last).top() > map.bottom(),
            "the last slider is in view without scrolling"
        );

        let slider = window.query_all_by_role(Role::Slider).nth(last + 1);
        slider
            .expect("the last indicator has a slider")
            .scroll_to_me();
        window.run();
        let slider = multiplier_slider(&window, last);
        assert!(slider.bottom() <= map.bottom(), "{slider:?} in {map:?}");
        assert_eq!(above(&window), before);

        slide_multiplier_to(&mut window, last, 1.0);
        assert_eq!(multiplier(&window, last), 10.0);
        let (map, moved) = (map_rect(&window), meshes_drawn(&window));
        assert_eq!(map, MAP_BEFORE);
        assert_ne!(moved, at_first);
        assert_eq!(above(&window), before);
    }

    /// The meshes are coloured anew while a slider is still held, before
    /// it is let go.
    #[test]
    fn the_map_follows_a_slider_while_it_is_held() {
        let mut window = window_of_sums();
        let at_first = meshes_drawn(&window);
        let slider = multiplier_slider(&window, 0);
        window.drag_at(slider.right_center());
        window.run();
        assert_ne!(meshes_drawn(&window), at_first);
        window.get_by_label("+4.4");
        window.drop_at(slider.right_center());
        window.run();
        window.get_by_label("+4.4");
    }

    /// A number typed with a space about it is taken as the number.
    #[test]
    fn a_number_typed_with_a_space_about_it_sets_the_multiplier() {
        let mut window = window_of_sums();
        type_multiplier(&mut window, 0, " 5 ");
        assert_eq!(multiplier(&window, 0), 5.0);
    }

    /// With the total chosen the list of multipliers still scrolls, so a
    /// multiplier far down it can be looked at.
    #[test]
    fn the_list_of_multipliers_scrolls_while_the_weighted_sum_is_not_shown() {
        let same: &[f64] = &[0.25, 0.25, 0.25];
        let many: Vec<(String, String)> = (0..40)
            .map(|at| (format!("X{at:02}"), format!("Indicator {at}")))
            .collect();
        let mut file: Vec<(&str, &str, &[f64])> = many
            .iter()
            .map(|(code, name)| (code.as_str(), name.as_str(), same))
            .collect();
        file.push(("QOL", "Total", &[2.0, 0.5, -1.0]));
        let mut window = window_on(dataset_of(&MESHES, &file));
        choose(&mut window, "Total");

        let before = multiplier_slider(&window, 3);
        window.hover_at(before.center());
        window.run();
        for _ in 0..5 {
            window.event(eframe::egui::Event::MouseWheel {
                unit: eframe::egui::MouseWheelUnit::Point,
                delta: eframe::egui::vec2(0.0, -40.0),
                phase: eframe::egui::TouchPhase::Move,
                modifiers: eframe::egui::Modifiers::NONE,
                source: eframe::egui::MouseWheelSource::Wheel,
            });
            window.run();
        }
        let after = multiplier_slider(&window, 3);
        assert!(after.top() < before.top() - 100.0, "{before:?} {after:?}");
    }

    /// The totals of [`FILE`] fall from above zero to below it, which no
    /// indicator of the file does, and its weighted sums rise.
    #[test]
    fn the_meshes_have_the_colours_of_what_is_chosen() {
        let mut window = window();
        assert_eq!(ends(&window), ["red", "blue"]);
        choose(&mut window, "Total");
        assert_eq!(ends(&window), ["blue", "red"]);
    }

    /// Opens the pull-down, so that its choices are on screen.
    fn open_the_choices(window: &mut Harness<'_, Option<Window>>) {
        window.get_by_role(Role::ComboBox).click();
        window.run();
    }

    /// Opens the pull-down and picks the choice named `name` from it.
    fn choose(window: &mut Harness<'_, Option<Window>>, name: &str) {
        open_the_choices(window);
        let choice = window
            .query_all_by_label(name)
            .find(|named| named.accesskit_node().role() == Role::Button)
            .expect("the pull-down has the choice");
        choice.scroll_to_me();
        window.run();
        window
            .query_all_by_label(name)
            .find(|named| named.accesskit_node().role() == Role::Button)
            .expect("the pull-down has the choice")
            .click();
        window.run();
    }

    /// Closed, the pull-down names what is shown, the weighted sum at first.
    /// Open, it has the weighted sum, the total, and then the indicators in
    /// the order the file has them, which is not the order of the file's
    /// rows, where the total comes last.
    #[test]
    fn the_choices_are_the_weighted_sum_the_total_then_the_indicators_of_the_file() {
        let mut window = window();
        window.get_by_label(SHOWN_LABEL);
        let shown = window.get_by_role(Role::ComboBox).accesskit_node().value();
        assert_eq!(shown.as_deref(), Some(WEIGHTED_SUM_LABEL));

        open_the_choices(&mut window);
        let offered = [WEIGHTED_SUM_LABEL, "Total", "Stations", "Floods"];
        let mut choices: Vec<_> = offered
            .into_iter()
            .flat_map(|name| window.query_all_by_label(name))
            .filter(|named| named.accesskit_node().role() == Role::Button)
            .map(|choice| {
                (
                    choice.rect().top(),
                    choice.accesskit_node().label().unwrap(),
                )
            })
            .collect();
        choices.sort_by(|above, below| above.0.total_cmp(&below.0));
        let names: Vec<_> = choices.into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, offered);
    }

    #[test]
    fn choosing_an_indicator_colours_the_meshes_by_it_and_changes_the_legend() {
        let mut window = window();
        choose(&mut window, "Total");
        // The total reaches 2, and the indicator 3.
        window.get_by_label("+2");
        window.get_by_label("-2");

        choose(&mut window, "Floods");

        assert_eq!(ends(&window), ["red", "blue"]);
        window.get_by_label("+3");
        window.get_by_label("-3");
        assert!(window.query_by_label("+2").is_none());
        let shown = window.get_by_role(Role::ComboBox).accesskit_node().value();
        assert_eq!(shown.as_deref(), Some("Floods"));
    }

    #[test]
    fn choosing_the_total_again_brings_its_colours_back() {
        let mut window = window();
        choose(&mut window, "Total");
        choose(&mut window, "Floods");
        choose(&mut window, "Total");
        assert_eq!(ends(&window), ["blue", "red"]);
        window.get_by_label("+2");
    }

    /// A file with more indicators than the open pull-down shows at once,
    /// the last of which falls where the total rises and has a name far
    /// longer than the panel is wide: the pull-down scrolls to it. Closed,
    /// the pull-down takes the room it takes for a short file, before that
    /// name is chosen and after, and so does the map.
    #[test]
    fn the_last_of_many_indicators_can_be_scrolled_to_and_chosen() {
        let same: &[f64] = &[0.25, 0.25, 0.25];
        let many: Vec<(String, String)> = (0..40)
            .map(|at| (format!("X{at:02}"), format!("Indicator {at}")))
            .collect();
        let long = "A name that goes on ".repeat(6);
        let mut file: Vec<(&str, &str, &[f64])> = many
            .iter()
            .map(|(code, name)| (code.as_str(), name.as_str(), same))
            .collect();
        file.push(("Y00", &long, &[3.0, 0.0, -3.0]));
        file.push(("QOL", "Total", &[-2.0, 0.5, 1.0]));

        let short = window();
        let room = |window: &Harness<'_, Option<Window>>| {
            let map = map_rect(window);
            (window.get_by_role(Role::ComboBox).rect(), map)
        };
        let mut window = window_on(dataset_of(&MESHES, &file));
        assert_eq!(room(&window), room(&short));
        choose(&mut window, "Total");
        assert_eq!(ends(&window), ["red", "blue"]);

        choose(&mut window, &long);
        assert_eq!(ends(&window), ["blue", "red"]);
        assert_eq!(room(&window), room(&short));
    }

    /// Where the slider for the opacity is: the first of the panel's.
    fn opacity_slider(window: &Harness<'_, Option<Window>>) -> Rect {
        let first = window.query_all_by_role(Role::Slider).next();
        first.expect("the panel has the slider").rect()
    }

    /// Presses and lets go on the slider for the opacity, `along` of the way
    /// from its left end to its right.
    fn slide_to(window: &mut Harness<'_, Option<Window>>, along: f32) {
        let slider = opacity_slider(window);
        press_along(window, slider, along);
    }

    /// Presses and lets go `along` of the way from the left end of `slider`
    /// to its right.
    fn press_along(window: &mut Harness<'_, Option<Window>>, slider: Rect, along: f32) {
        let at = slider.left_center() + eframe::egui::vec2(slider.width() * along, 0.0);
        window.drag_at(at);
        window.run();
        window.drop_at(at);
        window.run();
    }

    /// How much of the base map the first mesh's square covers, and the
    /// legend's bar past its ground, each of 255.
    fn covered(window: &Harness<'_, Option<Window>>) -> [u8; 2] {
        let corners = meshes_drawn(window);
        let bar = bar_drawn(window)[4].color;
        [corners[0].color.a(), bar.a()]
    }

    /// The slider is under its label. The meshes open letting the base map
    /// through; slid to the right end they hide it, to the left end they
    /// leave it as it is, and in between they cover more of it the further
    /// right. The legend's bar follows, and the colours keep their ends.
    #[test]
    fn the_slider_sets_how_much_of_the_base_map_the_meshes_cover() {
        let mut window = window();
        // The heading is the slider's label too, so the query takes in labels.
        let heading = by().label(OPACITY_LABEL).role(Role::Label).include_labels();
        let label = window.get(heading).rect();
        let slider = opacity_slider(&window);
        assert!(label.bottom() <= slider.top(), "{label:?} {slider:?}");
        assert_eq!(covered(&window), [OPENING_OPACITY; 2]);

        slide_to(&mut window, 1.0);
        assert_eq!(covered(&window), [255; 2]);
        assert_eq!(ends(&window), ["red", "blue"]);

        slide_to(&mut window, 0.0);
        assert_eq!(covered(&window), [0; 2]);

        slide_to(&mut window, 0.25);
        let [faint, _] = covered(&window);
        slide_to(&mut window, 0.75);
        let [strong, bar] = covered(&window);
        assert!(
            0 < faint && faint < strong && strong < 255,
            "{faint} {strong}"
        );
        assert_eq!(bar, strong);
    }

    /// Another indicator is painted as the slider was left, not as the tool
    /// opens.
    #[test]
    fn what_the_slider_set_stays_when_another_indicator_is_chosen() {
        let mut window = window();
        slide_to(&mut window, 1.0);
        choose(&mut window, "Floods");
        assert_eq!(covered(&window), [255; 2]);
        assert_eq!(ends(&window), ["red", "blue"]);
    }

    /// Moves the pointer to the middle of the square drawn for the mesh at
    /// `at` in [`MESHES`], and says where that is.
    fn point_at(window: &mut Harness<'_, Option<Window>>, at: usize) -> Pos2 {
        let corners = meshes_drawn(window);
        let places: Vec<_> = corners[4 * at..][..4]
            .iter()
            .map(|corner| corner.pos)
            .collect();
        let middle = Rect::from_points(&places).center();
        window.hover_at(middle);
        window.run();
        middle
    }

    /// Whether the window says any of what a readout says of the mesh at
    /// `at` in [`MESHES`]: a readout's labels, the mesh's code, or its
    /// municipality. A value is said only after the label of its line.
    fn reads_out(window: &Harness<'_, Option<Window>>, at: usize) -> bool {
        let city = city_of(MESHES[at]);
        [
            CODE_LABEL,
            MUNICIPALITY_LABEL,
            VALUE_LABEL,
            MESHES[at],
            &city,
        ]
        .into_iter()
        .any(|said| window.query_by_label(said).is_some())
    }

    /// The last mesh, whose total is -1 and whose value of the indicator is
    /// 3, with the total chosen: the legend has neither as a mark, so each
    /// is found as the readout alone writes it. The readout is a little way from the pointer, and
    /// with the pointer off the meshes the window says none of it.
    #[test]
    fn pointing_at_a_mesh_reads_out_its_code_its_municipality_and_the_value_shown() {
        let mut window = window();
        choose(&mut window, "Total");
        assert!(!reads_out(&window, 2));

        let pointer = point_at(&mut window, 2);
        let city = city_of(MESHES[2]);
        for said in [
            CODE_LABEL,
            MUNICIPALITY_LABEL,
            VALUE_LABEL,
            MESHES[2],
            &city,
            "-1",
        ] {
            let said = window.get_by_label(said).rect();
            assert!(!said.contains(pointer), "{said:?} under {pointer:?}");
            assert!(
                said.distance_to_pos(pointer) < 200.0,
                "{said:?} {pointer:?}"
            );
        }

        point_at(&mut window, 0);
        window.get_by_label(MESHES[0]);
        window.get_by_label(&city_of(MESHES[0]));
        assert!(window.query_by_label(MESHES[2]).is_none());
        assert!(window.query_by_label("-1").is_none());
    }

    /// The pull-down is chosen from with the pointer, which leaves the mesh
    /// to do so and comes back to it.
    #[test]
    fn the_value_read_out_is_that_of_what_the_colours_show() {
        let mut window = window();
        choose(&mut window, "Floods");
        point_at(&mut window, 2);
        window.get_by_label(MESHES[2]);
        window.get_by_label("3");
        assert!(window.query_by_label("-1").is_none());
    }

    /// The meshes are in the middle of the map, and its corner is far from
    /// them.
    #[test]
    fn pointing_away_from_the_meshes_reads_out_nothing() {
        let mut window = window();
        point_at(&mut window, 2);
        window.get_by_label(MESHES[2]);

        let map = map_rect(&window);
        window.hover_at(map.left_top() + eframe::egui::vec2(5.0, 5.0));
        window.run();
        assert!(!reads_out(&window, 2));
    }

    /// The map dragged until the meshes are under the panel beside it, and
    /// the pointer put where the last of them would be drawn: it is on the
    /// panel and not on the map, so it is on no mesh, during the drag, which
    /// began on that mesh, and after it.
    #[test]
    fn pointing_at_the_panel_over_a_mesh_reads_out_nothing() {
        let mut window = window();
        let (map, corners) = (map_rect(&window), meshes_drawn(&window));
        let places: Vec<_> = corners[8..].iter().map(|corner| corner.pos).collect();
        let from = Rect::from_points(&places).center();
        let to = eframe::egui::pos2(map.left() / 2.0, from.y);
        // A drag has the map drawn again and again, so frames are counted
        // out. The pointer rests before it lets go, so that the map does too.
        window.hover_at(from);
        window.run();
        window.get_by_label(MESHES[2]);
        window.drag_at(from);
        window.run_steps(2);
        window.hover_at(to);
        window.run_steps(10);
        assert!(!reads_out(&window, 2));
        window.drop_at(to);
        window.run_steps(10);

        let (map, corners) = (map_rect(&window), meshes_drawn(&window));
        let places: Vec<_> = corners[8..].iter().map(|corner| corner.pos).collect();
        let square = Rect::from_points(&places);
        assert!(square.right() < map.left(), "{square:?} beside {map:?}");
        window.hover_at(square.center());
        window.run_steps(3);
        assert_eq!(meshes_drawn(&window), corners, "the map came to rest");
        assert!(!reads_out(&window, 2));
    }

    /// A file with many indicators whose names are far longer than the panel
    /// is wide: open, the pull-down reaches over the map and covers the last
    /// mesh. The pointer where that mesh is drawn is on a choice and not on
    /// the map, so it is on no mesh.
    #[test]
    fn pointing_at_a_choice_over_a_mesh_reads_out_nothing() {
        let same: &[f64] = &[0.25, 0.25, 0.25];
        let long = " with a name that goes on".repeat(5);
        let many: Vec<(String, String)> = (0..40)
            .map(|at| (format!("X{at:02}"), format!("Indicator {at}{long}")))
            .collect();
        let mut file: Vec<(&str, &str, &[f64])> = many
            .iter()
            .map(|(code, name)| (code.as_str(), name.as_str(), same))
            .collect();
        file.push(("QOL", "Total", &[2.0, 0.5, -1.0]));
        let mut window = window_on(dataset_of(&MESHES, &file));
        let corners = meshes_drawn(&window);
        let places: Vec<_> = corners[8..].iter().map(|corner| corner.pos).collect();
        let mesh = Rect::from_points(&places).center();

        open_the_choices(&mut window);
        let covered = many
            .iter()
            .flat_map(|(_, name)| window.query_all_by_label(name))
            .any(|choice| choice.rect().contains(mesh));
        assert!(covered, "no choice lies over the mesh at {mesh:?}");
        window.hover_at(mesh);
        window.run();
        assert!(!reads_out(&window, 2));
    }

    /// A municipality's name far longer than the panel is wide, and a value
    /// of eighteen characters, too long for one line of the readout: each is
    /// read out in full beside the pointer, and the panel and the map are
    /// where they are with nothing read out.
    #[test]
    fn a_long_name_and_a_long_value_are_read_out_in_full_and_move_nothing() {
        let city = ["A municipality whose name goes on"; 6].join(" and ");
        // A third, written with every figure it has.
        let value = (1.0_f64 / 3.0).to_string();
        let mut file = String::from(
            "KeyCode,PrefectureCode,CityCode,Prefecture,City,IndicatorCode,Indicator,Value\n",
        );
        for code in MESHES {
            writeln!(
                file,
                "{code},00,00000,a prefecture,{city},QOL,Total,{value}"
            )
            .unwrap();
        }
        let dataset = Dataset::read(file.as_bytes()).expect("a file made to be read");
        let mut window = window_on(dataset);
        choose(&mut window, "Total");
        let room = |window: &Harness<'_, Option<Window>>| {
            let map = map_rect(window);
            (window.get_by_role(Role::ComboBox).rect(), map)
        };
        let without = room(&window);

        point_at(&mut window, 2);
        assert_eq!(room(&window), without);
        // A line cut short would be as high as the code's one line.
        let line = window.get_by_label(MESHES[2]).rect().height();
        for said in [&city, &value] {
            let said = window.get_by_label(said).rect();
            assert!(said.height() > 1.5 * line, "{said:?} on a line of {line}");
        }
        for label in [CODE_LABEL, MUNICIPALITY_LABEL, VALUE_LABEL] {
            let label = window.get_by_label(label).rect();
            let said = window.get_by_label(MESHES[2]).rect();
            assert!(label.right() < said.left(), "{label:?} {said:?}");
        }
    }

    /// The pointer goes from a mesh with a short name straight to one with a
    /// long name, which is read out in the room it has when it is pointed at
    /// from off the meshes.
    #[test]
    fn a_long_name_after_a_short_one_is_read_out_as_it_is_by_itself() {
        let long = "A municipality of a middling name";
        let mut file = String::from(
            "KeyCode,PrefectureCode,CityCode,Prefecture,City,IndicatorCode,Indicator,Value\n",
        );
        for (code, city) in MESHES.iter().zip(["Ab", "Ab", long]) {
            writeln!(file, "{code},00,00000,a prefecture,{city},QOL,Total,1").unwrap();
        }
        let read = || Dataset::read(file.as_bytes()).expect("a file made to be read");

        let mut window = window_on(read());
        point_at(&mut window, 2);
        let by_itself = window.get_by_label(long).rect();

        let mut window = window_on(read());
        point_at(&mut window, 0);
        point_at(&mut window, 2);
        assert_eq!(window.get_by_label(long).rect(), by_itself);
    }

    /// In the window as it opens, a negative value of sixteen characters, as
    /// long as one under a thousandth is written to ten figures, is on one
    /// line: broken, its sign would stand on a line by itself.
    #[test]
    fn a_value_of_sixteen_characters_is_read_out_on_one_line() {
        let value = "-0.0001234567891";
        let mut file = String::from(
            "KeyCode,PrefectureCode,CityCode,Prefecture,City,IndicatorCode,Indicator,Value\n",
        );
        for code in MESHES {
            writeln!(
                file,
                "{code},00,00000,a prefecture,a city,QOL,Total,{value}"
            )
            .unwrap();
        }
        let dataset = Dataset::read(file.as_bytes()).expect("a file made to be read");
        let mut window = window_on(dataset);
        choose(&mut window, "Total");
        window.set_size(SIZE.into());
        // The statements of the sources wrap anew, and the map with them.
        window.run_steps(5);
        point_at(&mut window, 2);
        let line = window.get_by_label(MESHES[2]).rect().height();
        let said = window.get_by_label(value).rect();
        assert_eq!(said.height(), line, "{said:?}");
    }

    /// A reach too large and one too small for the legend to write in the
    /// room a mark has: the panel stays as wide, so the map is where a file of
    /// ordinary values has it.
    #[test]
    fn a_mark_too_long_for_the_legend_leaves_the_map_where_it_is() {
        let map = map_rect(&window());
        for reach in [1e-300, 1e300] {
            let values: &[f64] = &[-reach, 0.0, reach];
            let mut window = window_on(dataset_of(&MESHES, &[("QOL", "Total", values)]));
            choose(&mut window, "Total");
            assert_eq!(map_rect(&window), map, "a reach of {reach:e}");
        }
    }

    /// The bar is over its marks, with the mark of the lower end under the
    /// end where the bar is red and that of the upper end where it is blue.
    #[test]
    fn the_legend_puts_each_mark_under_the_colour_it_stands_for() {
        let mut window = window();
        choose(&mut window, "Total");
        let bar = bar_drawn(&window);
        // The first four corners are the bar's ground; a step of colour
        // follows for each four after them, from the left.
        let (left, right) = (bar[4], bar[bar.len() - 1]);
        let redder = |corner: Vertex| i16::from(corner.color.r()) - i16::from(corner.color.b());
        let lowest = window.get_by_label("-2").rect();
        let middle = window.get_by_label("0").rect();
        let highest = window.get_by_label("+2").rect();

        assert!(
            redder(left) > 20 && redder(right) < -20,
            "{left:?} {right:?}"
        );
        assert!(left.pos.x < right.pos.x, "{left:?} {right:?}");
        assert!(lowest.center().x < middle.center().x && middle.center().x < highest.center().x);
        assert!(
            (lowest.left() - left.pos.x).abs() < 8.0,
            "{lowest:?} {left:?}"
        );
        assert!(
            (highest.right() - right.pos.x).abs() < 8.0,
            "{highest:?} {right:?}"
        );
        assert!(bar.iter().all(|corner| corner.pos.y <= lowest.top()));
    }

    #[test]
    fn the_sources_are_stated() {
        let window = window();
        window.get_by_label(DATA_LABEL);
        window.get_by_label(dataset::SOURCE);
        window.get_by_label(BASE_MAP_LABEL);
        window.get_by_label(basemap::SOURCE);
        window.get_by_label(basemap::SHORELINE_CREDIT);
    }

    #[test]
    fn the_base_maps_source_links_to_the_list_of_tiles() {
        let mut window = window();
        window.get_by_label(basemap::SOURCE).click();
        // The click reaches the link in one of the next frames, and each
        // frame's output replaces the last, so each is read.
        let mut opened = Vec::new();
        for _ in 0..3 {
            window.step();
            let commands = &window.output().platform_output.commands;
            opened.extend(commands.iter().filter_map(|command| match command {
                OutputCommand::OpenUrl(open) => Some(open.url.clone()),
                _ => None,
            }));
        }
        assert_eq!(opened, [basemap::TILE_LIST]);
    }

    /// The window's own context has the font, before egui's own.
    #[test]
    fn the_window_draws_its_text_in_the_font() {
        let window = window();
        let font = JapaneseFont::installed().expect("macOS has the font");
        let name = font.into_insert(FontPriority::Highest).name;
        let families = window
            .ctx
            .fonts(|fonts| fonts.definitions().families.clone());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            assert_eq!(families[&family][0], name);
            assert!(families[&family].len() > 1, "egui's fonts are gone");
        }
    }

    /// Whether the fonts lack a character of `text`, with the Japanese
    /// `font` after egui's own, or with egui's alone where there is none.
    /// egui tells a missing character by the font that draws the mark for
    /// one, which is the first font, so with the Japanese font first it would
    /// report every character of that font as missing.
    fn lacks(text: &str, font: Option<JapaneseFont>) -> bool {
        let mut harness = Harness::new_ui(|_| {});
        if let Some(font) = font {
            harness.ctx.add_font(font.into_insert(FontPriority::Lowest));
        }
        harness.run();
        harness
            .ctx
            .fonts_mut(|fonts| !fonts.has_glyphs(&FontId::default(), text))
    }

    /// Everything the screen states is drawn as written, with no character
    /// left to the mark that stands for a missing one.
    #[test]
    fn the_font_has_every_character_of_the_statements() {
        let stated = [
            SHOWN_LABEL,
            WEIGHTED_SUM_LABEL,
            MULTIPLIERS_LABEL,
            ALL_ONES_LABEL,
            ALL_ZEROS_LABEL,
            OPACITY_LABEL,
            CODE_LABEL,
            MUNICIPALITY_LABEL,
            VALUE_LABEL,
            DATA_LABEL,
            dataset::SOURCE,
            BASE_MAP_LABEL,
            basemap::SOURCE,
            basemap::SHORELINE_CREDIT,
        ];
        for text in stated {
            let font = JapaneseFont::installed().expect("macOS has the font");
            assert!(!lacks(text, Some(font)), "{text}");
        }
    }

    /// The check above can fail: egui's own fonts lack the Japanese ones.
    #[test]
    fn without_the_font_the_statements_cannot_be_drawn() {
        for text in [DATA_LABEL, dataset::SOURCE, BASE_MAP_LABEL, basemap::SOURCE] {
            assert!(lacks(text, None), "{text}");
        }
    }

    /// Every real file: what the window offers and draws is what an
    /// independent reading of the file finds.
    #[test]
    #[ignore = "reads the real files in the folder QOL_REWEIGHT_REAL_FILES names"]
    #[expect(clippy::float_cmp, reason = "a value is shown exactly as published")]
    fn a_real_file_is_offered_and_drawn_as_it_reads() {
        for path in real_files() {
            let name = path.display();
            let text = std::fs::read_to_string(&path).expect("the file is UTF-8");
            let mut rows = csv::Reader::from_reader(text.trim_start_matches('\u{feff}').as_bytes());
            let column = |name: &str| {
                let headers = rows.headers().expect("a header row");
                headers
                    .iter()
                    .position(|header| header == name)
                    .expect("the column")
            };
            let [key_code, indicator_code, indicator, value] =
                ["KeyCode", "IndicatorCode", "Indicator", "Value"].map(column);
            // The indicators' names in the order the file first has them,
            // the total's set apart, and each value by its mesh and name.
            let mut meshes = Vec::new();
            let mut seen = HashSet::new();
            let mut indicators = Vec::new();
            let mut total = None;
            let mut values = HashMap::new();
            for row in rows.records() {
                let row = row.expect("a row");
                let (mesh, name) = (row[key_code].to_owned(), row[indicator].to_owned());
                if seen.insert(mesh.clone()) {
                    meshes.push(mesh.clone());
                }
                if &row[indicator_code] == "QOL" {
                    total = Some(name.clone());
                } else if !indicators.contains(&name) {
                    indicators.push(name.clone());
                }
                let value: f64 = row[value].parse().expect("a number");
                values.insert((mesh, name), value);
            }
            let mut offered = vec![total.expect("the file has a total")];
            offered.extend(indicators);

            let dataset = Dataset::open(path.as_os_str()).expect("the tool reads the file");
            let names: Vec<_> = dataset.published().map(Series::name).collect();
            assert!(names == offered, "{name}: the choices are not the file's");
            let codes: Vec<_> = dataset.meshes().iter().map(Mesh::code).collect();
            assert!(codes == meshes, "{name}: the meshes are not the file's");
            for series in dataset.published() {
                for (mesh, shown) in dataset.meshes().iter().zip(series.values()) {
                    let published = values[&(mesh.code().to_owned(), series.name().to_owned())];
                    assert!(
                        *shown == published,
                        "{name}: {} of mesh {} is not as published",
                        series.name(),
                        mesh.code()
                    );
                }
            }

            let count = dataset.meshes().len();
            let mut window = window_on(dataset);
            // A search that finds nothing would print the whole window, the
            // legend's marks with it, so each search here says only that it
            // found nothing.
            let shown = |window: &Harness<'_, Option<Window>>| {
                let pull_down = window.query_all_by_role(Role::ComboBox).next();
                pull_down.and_then(|pull_down| pull_down.accesskit_node().value())
            };
            assert!(
                shown(&window).as_deref() == Some(WEIGHTED_SUM_LABEL),
                "{name}: the weighted sum is not shown first"
            );
            let map = window
                .query_all_by_role_and_label(Role::Image, MAP_LABEL)
                .next();
            let Some(map) = map else {
                panic!("{name}: the window has no map");
            };
            let map = map.rect();
            let drawings = drawings_of_the_meshes(&window, map);
            let squares = drawings
                .iter()
                .map(|(_, corners, in_place)| (corners.len(), *in_place));
            assert!(
                squares.eq([(4 * count, true)]),
                "{name}: not every mesh is drawn once"
            );

            let last = offered[offered.len() - 1].as_str();
            let Some(pull_down) = window.query_all_by_role(Role::ComboBox).next() else {
                panic!("{name}: the window has no pull-down");
            };
            pull_down.click();
            window.run();
            // Into view first, then clicked where it then is.
            for step in 0..2 {
                let found = window
                    .query_all_by_label(last)
                    .find(|named| named.accesskit_node().role() == Role::Button);
                let Some(found) = found else {
                    panic!("{name}: the open pull-down lacks the last indicator");
                };
                if step == 0 {
                    found.scroll_to_me();
                } else {
                    found.click();
                }
                window.run();
            }
            assert!(
                shown(&window).as_deref() == Some(last),
                "{name}: the last indicator cannot be chosen"
            );
        }
    }
}
