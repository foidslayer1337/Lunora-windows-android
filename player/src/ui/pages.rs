use egui::{Align2, Color32, CursorIcon, Key, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, WidgetInfo, Role, pos2, vec2};

use super::widgets::*;
use crate::app::{Act, App, Dialog, Item, Page, Place, Then};
use crate::covers::Covers;
use crate::gpu::Pane;
use crate::import;
use crate::language::{show, tr};
use crate::library::{Song, clock};
use crate::local::artist;
use crate::player::Playback;

/// Space under the last row, so the floating player never covers it.
const TAIL: f32 = 128.;
const ROW: f32 = 58.;

pub fn page(app: &mut App, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    // A page comes up a little and out of the dark.
    let age = (app.page_since.elapsed().as_secs_f32() / 0.26).min(1.);
    let shown = 1. - (1. - age).powi(3);
    if age < 1. {
        ctx.request_repaint();
    }
    ui.multiply_opacity(shown);
    let area = ui.max_rect().translate(vec2(0., (1. - shown) * 14.));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(area).id_salt(app.page as u8));
    let ui = &mut ui;
    match app.page {
        Page::Search => search(app, ui),
        Page::Library => match app.detail {
            Some(uid) => playlist(app, ui, uid),
            None => shelf(app, ui),
        },
        Page::Player => scroll(ui, |ui| player(app, ui)),
        Page::Stats => scroll(ui, |ui| stats(app, ui)),
        Page::Settings => scroll(ui, |ui| settings(app, ui)),
    }
}

fn scroll(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.set_width(ui.available_width() - 14.);
        ui.add_space(22.);
        add(ui);
        ui.add_space(TAIL);
    });
}

fn wrap(ui: &mut Ui, gap: f32, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        ui.spacing_mut().interact_size.y = 0.;
        ui.horizontal_wrapped(add);
    });
}

// Songs

struct Rows<'a> {
    songs: &'a [Song],
    place: Place,
    player: &'a Playback,
    covers: &'a mut Covers,
    acts: &'a mut Vec<Act>,
    wanted: &'a mut Vec<Song>,
}

fn rows(ui: &mut Ui, list: Rows) {
    let owner = match list.place {
        Place::Results => None,
        Place::Playlist(uid) => Some(uid),
    };
    let salt = (owner, list.place == Place::Results && !list.songs.is_empty());
    let Rows { songs, place, player, covers, acts, wanted } = list;
    ScrollArea::vertical().id_salt(salt).auto_shrink(false).show_viewport(ui, |ui, view| {
        let width = ui.available_width() - 14.;
        ui.set_height(songs.len() as f32 * ROW + TAIL);
        let top = ui.min_rect().top();
        // Only rows that can be seen exist at all.
        let first = (view.top() / ROW).floor().max(0.) as usize;
        let last = ((view.bottom() / ROW).ceil().max(0.) as usize).min(songs.len());
        for at in first..last {
            let song = &songs[at];
            let rect = Rect::from_min_size(pos2(ui.min_rect().left(), top + at as f32 * ROW), vec2(width, ROW - 4.));
            if song.duration_ms == 0 && owner.is_some() {
                wanted.push(song.clone());
            }
            row(ui, rect, at, song, place, player.is_current(song, owner), player.wanted, songs.len(), covers, acts);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, rect: Rect, at: usize, song: &Song, place: Place, current: bool, wanted: bool, count: usize, covers: &mut Covers, acts: &mut Vec<Act>) {
    let id = ui.scope_id().with(("row", at, song.key()));
    let response = ui.interact(rect, id, Sense::click());
    let playing = current && wanted;
    response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, current, format!("{}, {}", song.name, artist(&song.artist))));
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_author_id("Song"));
    let play = Rect::from_min_size(rect.min + vec2(6., 5.), vec2(44., 44.));
    let more = Rect::from_min_size(pos2(rect.right() - 42., rect.center().y - 18.), vec2(36., 36.));
    let near = ui.rect_contains_pointer(rect);
    let hover = ease(ui.ctx(), id.with("hover"), near || response.has_focus());
    let skin = Skin::of(ui.ctx());
    if current {
        pane(ui, rect, Pane { radius: 17., film: 0.02, tint: rgba(skin.mint, 0.13), rim: 0.42, glow: 0.07, ..Default::default() });
    } else if hover > 0.01 {
        pane(ui, rect, Pane { radius: 17., film: 0.055, rim: 0.22, glow: 0.07, opacity: hover, ..Default::default() });
    }
    // The cover is also the play button.
    let button = ui.interact(play, id.with("play"), Sense::click());
    name(ui, &button, Role::Button, "RowPlay", &if playing { tr("Wstrzymaj odtwarzanie", "Pause playback").to_owned() } else { trf!("Odtwórz {}", "Play {}", song.name) });
    let button = button.on_hover_cursor(CursorIcon::PointingHand);
    picture(ui, play, 11., covers.get(&song.image, 96), 0.);
    let veil = if current || song.image.is_empty() { 1. } else { hover };
    if veil > 0.01 {
        ui.painter().rect_filled(play, 11., Color32::from_rgba_unmultiplied(8, 16, 24, (120. * veil) as u8));
        let turn = ease(ui.ctx(), id.with("turn"), playing);
        glyph(ui.painter(), play.center(), 13. * (0.5 + 0.5 * turn), icon::PAUSE, 0., INK.gamma_multiply(turn * veil));
        glyph(ui.painter(), play.center() + vec2(1., 0.), 13. * (1. - 0.5 * turn), icon::PLAY, 0., INK.gamma_multiply((1. - turn) * veil));
    }
    let time = if song.duration_ms > 0 { clock(song.duration_ms) } else { String::new() };
    let time = line(ui, pos2(more.left() - 8., rect.center().y), Align2::RIGHT_CENTER, &time, font(12.5, Weight::Plain), MUTED, 90.);
    let left = play.right() + 13.;
    let width = more.left() - 22. - time.x - left;
    line(ui, pos2(left, rect.center().y - 1.), Align2::LEFT_BOTTOM, &song.name, font(14.5, Weight::Semi), if current { skin.mint } else { INK }, width);
    line(ui, pos2(left, rect.center().y + 2.), Align2::LEFT_TOP, artist(&song.artist), font(13., Weight::Plain), MUTED, width);
    let mut child = ui.new_child(UiBuilder::new().max_rect(more).id_salt(id));
    let options = icon_button(&mut child, more, IconButton { icon: icon::MORE, id: "RowOptions", text: tr("Opcje utworu", "Song options"), size: 17., stroke: 0., enabled: true });

    let keyboard = response.clicked() && !response.clicked_by(egui::PointerButton::Primary);
    if button.clicked() || response.double_clicked() || keyboard {
        acts.push(Act::Play(place, at));
    }
    if options.clicked() || response.secondary_clicked() {
        let point = if options.clicked() { more.left_bottom() + vec2(-150., 4.) } else { ui.input(|i| i.pointer.interact_pos()).unwrap_or(more.min) };
        let item = |text: &str, act: Option<Act>| Item { text: text.into(), act };
        let mut items = vec![
            item(if playing { tr("Wstrzymaj", "Pause") } else { tr("Odtwórz", "Play") }, Some(Act::Play(place, at))),
            item(tr("Dodaj do playlisty", "Add to playlist"), Some(Act::Choose(song.clone()))),
        ];
        if let Place::Playlist(uid) = place {
            items.push(item(tr("Przesuń wyżej", "Move up"), (at > 0).then_some(Act::Move(uid, at, -1))));
            items.push(item(tr("Przesuń niżej", "Move down"), (at + 1 < count).then_some(Act::Move(uid, at, 1))));
            items.push(item(tr("Usuń z playlisty", "Remove from playlist"), Some(Act::Remove(uid, at))));
        }
        acts.push(Act::Menu(point, items));
    }
}

fn show_rows(app: &mut App, ui: &mut Ui, place: Place) {
    let mut acts = vec![];
    let songs = match place {
        Place::Results => &app.results,
        Place::Playlist(uid) => match app.library.playlist(uid) {
            Some(list) => &list.songs,
            None => return,
        },
    };
    rows(ui, Rows { songs, place, player: &app.player, covers: &mut app.covers, acts: &mut acts, wanted: &mut app.lengths_wanted });
    for act in acts {
        app.act(act);
    }
}

// Pages

fn search(app: &mut App, ui: &mut Ui) {
    ui.add_space(22.);
    let width = ui.available_width() - 18.;
    let top = ui.cursor().min;
    let right = |offset: f32, w: f32| Rect::from_min_size(pos2(top.x + width - offset - w, top.y + 2.), vec2(w, 34.));
    let has_songs = app.library.playlists.iter().any(|p| !p.songs.is_empty());
    if app.home && has_songs {
        let look = button(tr("Odśwież", "Refresh"), "FeedRefresh").height(34.).enabled(!app.feed_busy);
        let w = look.width(ui);
        if look.at(ui, right(0., w)).clicked() {
            app.go_home(true);
        }
    } else if !app.home {
        let look = button(tr("Dla Ciebie", "For You"), "FeedBack").height(34.);
        let w = look.width(ui);
        if look.at(ui, right(0., w)).clicked() {
            app.leave_results();
        }
        line(ui, pos2(top.x + width - w - 16., top.y + 19.), Align2::RIGHT_CENTER, &app.results.len().to_string(), font(12.5, Weight::Plain), MUTED, 80.);
    }
    let title = heading(ui, show(app.heading));
    name(ui, &title, Role::Label, "SearchHeading", show(app.heading));
    if app.home && !app.feed_note.is_empty() {
        let note = app.feed_note.clone();
        line(ui, ui.cursor().min + vec2(1., 2.), Align2::LEFT_TOP, &note, font(13., Weight::Plain), MUTED, width - 130.);
        ui.add_space(20.);
    }
    ui.add_space(14.);

    let start = ui.cursor().min;
    let run = button(tr("Szukaj", "Search"), "RunSearch").kind(Kind::Primary).height(44.).enabled(!app.query.trim().is_empty());
    let run_width = run.width(ui).max(96.);
    let place = Rect::from_min_size(start, vec2(width - run_width - 9., 44.));
    let look = Field { id: "Query", label: tr("Artysta, utwór lub link do playlisty", "Artist, song or playlist link"), hint: tr("Utwór, wykonawca lub link do playlisty", "Song, artist or playlist link"), limit: 2048, lead: Some(icon::SEARCH) };
    let had = !app.query.is_empty();
    let query = field(ui, place, &mut app.query, look);
    if std::mem::take(&mut app.focus_query) {
        query.request_focus();
        let mut state = egui::TextEdit::load_state(ui.ctx(), query.id).unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(app.query.chars().count()))));
        state.store(ui.ctx(), query.id);
    }
    let go = run.at(ui, Rect::from_min_size(pos2(place.right() + 9., start.y), vec2(run_width, 44.))).clicked();
    let enter = query.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    if go || enter {
        app.search();
    } else if had && app.query.is_empty() && !app.home {
        app.leave_results();
    }
    ui.add_space(44. + 12.);
    if app.home && !has_songs {
        ui.set_width(width);
        panel(ui, 20., |ui| {
            title_row(ui, tr("Twój pierwszy miks", "Your first mix"), |ui, rect| {
                let text = if app.library.playlists.is_empty() { tr("Utwórz playlistę", "Create a playlist") } else { tr("Biblioteka", "Library") };
                let look = button(text, "StartLibrary").kind(Kind::Primary);
                let w = look.width(ui);
                if look.at(ui, Rect::from_min_size(pos2(rect.right() - w, rect.top()), vec2(w, 36.))).clicked() {
                    if app.library.playlists.is_empty() { ask_new(app) } else { app.open_tab(Page::Library) }
                }
            });
            ui.add_space(6.);
            words(ui, tr("Dodaj utwory do playlisty, żeby odkrywać podobną muzykę.", "Add songs to a playlist to discover similar music."), 14., Weight::Plain, MUTED);
        });
        return;
    }
    show_rows(app, ui, Place::Results);
}

/// A title with something at the right end of its line.
fn title_row(ui: &mut Ui, text: &str, add: impl FnOnce(&mut Ui, Rect)) {
    let rect = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), 36.));
    line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font(20., Weight::Semi), INK, rect.width() * 0.6);
    add(ui, rect);
    ui.add_space(36.);
}

fn ask_new(app: &mut App) {
    app.ask(Dialog::Prompt { title: tr("Nowa playlista", "New playlist"), hint: tr("Nazwa playlisty", "Playlist name"), text: String::new(), then: Then::NewList(None) });
}

fn shelf(app: &mut App, ui: &mut Ui) {
    ui.add_space(22.);
    heading(ui, tr("Biblioteka", "Library"));
    ui.add_space(14.);
    wrap(ui, 8., |ui| {
        if button(tr("Nowa playlista", "New playlist"), "NewList").kind(Kind::Primary).show(ui).clicked() {
            ask_new(app);
        }
        if button(tr("Importuj playlistę", "Import playlist"), "OpenImport").show(ui).clicked() {
            if app.import.is_some() { app.say(tr("Import już trwa.", "An import is already running.")) } else { app.ask(Dialog::Import { link: String::new() }) }
        }
    });
    ui.add_space(10.);
    if app.library.playlists.is_empty() {
        words(ui, tr("Brak zapisanych playlist", "No saved playlists"), 14., Weight::Plain, MUTED);
        return;
    }
    let mut acts = vec![];
    ScrollArea::vertical().id_salt("shelf").auto_shrink(false).show_viewport(ui, |ui, view| {
        let count = app.library.playlists.len();
        let width = ui.available_width() - 12.;
        let columns = (width / 178.).floor().max(1.);
        let cell = vec2(width / columns, 0.);
        let art = (cell.x - 22.).min(210.);
        let height = art + 78.;
        let lines = (count as f32 / columns).ceil();
        ui.set_height(lines * height + TAIL);
        let origin = ui.min_rect().min - vec2(8., 0.);
        for (at, list) in app.library.playlists.iter().enumerate() {
            let (x, y) = (at as f32 % columns, (at as f32 / columns).floor());
            if (y + 1.) * height < view.top() || y * height > view.bottom() {
                continue;
            }
            let rect = Rect::from_min_size(origin + vec2(x * cell.x, y * height), vec2(art + 16., height - 8.));
            let response = ui.interact(rect, ui.scope_id().with(("card", list.uid)), Sense::click());
            name(ui, &response, Role::Button, "PlaylistCard", &trf!("Otwórz playlistę {}", "Open playlist {}", list.name));
            let hover = ease(ui.ctx(), response.id.with("hover"), response.hovered() || response.has_focus());
            let press = spring(ui.ctx(), response.id.with("press"), response.is_pointer_button_down_on() as u8 as f32, 28., 0.5).0;
            if hover > 0.01 {
                pane(ui, rect.shrink(press * 2.), Pane { radius: 25., film: 0.07, rim: 0.35, glow: 0.09, opacity: hover, ..Default::default() });
            }
            let cover = Rect::from_min_size(rect.min + vec2(8., 8.), vec2(art, art)).shrink(press * 3. - hover * 1.5);
            let image = list.cover().to_owned();
            picture(ui, cover, 19., app.covers.get(&image, 300), 0.28);
            pane(ui, cover, Pane { radius: 19., film: 0., rim: 0.42, glow: 0.10 * hover, ..Default::default() });
            let left = rect.left() + 11.;
            line(ui, pos2(left, cover.bottom() + 9.), Align2::LEFT_TOP, &list.name, font(14.5, Weight::Semi), INK, art - 6.);
            let mut about = list.summary();
            let from = import::provider(list.link());
            if !from.is_empty() {
                about = format!("{about}  ·  {from}");
            }
            line(ui, pos2(left, cover.bottom() + 30.), Align2::LEFT_TOP, &about, font(12.5, Weight::Plain), MUTED, art - 6.);
            if response.clicked() {
                acts.push(Act::Open(list.uid));
            }
            if response.secondary_clicked() {
                let point = ui.input(|i| i.pointer.interact_pos()).unwrap_or(rect.center());
                let rename = Dialog::Prompt { title: tr("Zmień nazwę", "Rename"), hint: tr("Nazwa playlisty", "Playlist name"), text: list.name.clone(), then: Then::Rename(list.uid) };
                acts.push(Act::Menu(
                    point,
                    vec![
                        Item { text: tr("Otwórz", "Open").into(), act: Some(Act::Open(list.uid)) },
                        Item { text: tr("Odtwórz", "Play").into(), act: (!list.songs.is_empty()).then_some(Act::Play(Place::Playlist(list.uid), 0)) },
                        Item { text: tr("Zmień nazwę", "Rename").into(), act: Some(Act::Ask(rename)) },
                        Item { text: tr("Usuń playlistę", "Delete playlist").into(), act: Some(Act::Ask(Dialog::Remove { uid: list.uid, name: list.name.clone() })) },
                    ],
                ));
            }
            response.on_hover_cursor(CursorIcon::PointingHand);
        }
    });
    for act in acts {
        app.act(act);
    }
}

fn playlist(app: &mut App, ui: &mut Ui, uid: u64) {
    let Some(list) = app.library.playlist(uid) else {
        app.detail = None;
        return;
    };
    let (title, shuffle, count, missing, link) = (list.name.clone(), list.shuffle, list.songs.len(), list.missing.clone(), list.link().to_owned());
    let summary = list.summary();
    ui.add_space(22.);
    let top = ui.cursor().min;
    let back = Rect::from_min_size(top + vec2(-6., 0.), vec2(38., 38.));
    if icon_button(ui, back, IconButton { icon: icon::BACK, id: "BackShelf", text: tr("Playlisty", "Playlists"), size: 15., stroke: 2., enabled: true }).clicked() {
        app.open_tab(Page::Library);
    }
    let width = ui.available_width();
    line(ui, pos2(top.x + 42., top.y + 19.), Align2::LEFT_CENTER, &title, font(30., Weight::Bold), INK, width - 190.);
    line(ui, pos2(top.x + width - 20., top.y + 21.), Align2::RIGHT_CENTER, &summary, font(12.5, Weight::Plain), MUTED, 130.);
    ui.add_space(50.);
    wrap(ui, 8., |ui| {
        let playing = app.player.owner == Some(uid) && app.player.wanted;
        if button(if playing { tr("Wstrzymaj", "Pause") } else { tr("Odtwórz", "Play") }, "PlayList").kind(Kind::Primary).lead(if playing { icon::PAUSE } else { icon::PLAY }).enabled(count > 0).show(ui).clicked() {
            if app.player.owner == Some(uid) && app.player.current.is_some() {
                app.toggle();
            } else {
                app.act(Act::Play(Place::Playlist(uid), if shuffle { crate::discovery::now() as usize % count.max(1) } else { 0 }));
            }
        }
        if button(tr("Losowo", "Shuffle"), "Shuffle").primary(shuffle).enabled(count > 1).show(ui).clicked() {
            app.set_shuffle(uid, !shuffle);
        }
        if button(tr("Zmień nazwę", "Rename"), "RenameList").show(ui).clicked() {
            app.ask(Dialog::Prompt { title: tr("Zmień nazwę", "Rename"), hint: tr("Nazwa playlisty", "Playlist name"), text: title.clone(), then: Then::Rename(uid) });
        }
        if button(tr("Dodaj grany utwór", "Add current song"), "SaveCurrentButton").enabled(app.player.current.is_some()).show(ui).clicked()
            && let Some(song) = app.player.current.clone()
        {
            app.add(song, uid);
        }
        if !missing.is_empty() && app.import.is_none() {
            if button(tr("Ponów brakujące", "Retry missing"), "RetryMissing").show(ui).clicked() {
                app.import_list(link, true);
            }
            let text = trf!("Bez dopasowania ({})", "Not matched ({})", missing.len());
            if button(&text, "MissPanel").primary(app.show_missing).show(ui).clicked() {
                app.show_missing = !app.show_missing;
            }
        }
    });
    ui.add_space(10.);
    if app.show_missing && !missing.is_empty() && app.import.is_none() {
        ui.set_width(width - 18.);
        panel(ui, 12., |ui| {
            ScrollArea::vertical().id_salt("missing").max_height(136.).auto_shrink([false, true]).show_rows(ui, 24., missing.len(), |ui, range| {
                for row in &missing[range] {
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::hover());
                    let response = ui.interact(rect, ui.scope_id().with(("miss", &row.key)), Sense::click());
                    let page = import::original(&row.id);
                    let colour = if response.hovered() && page.is_some() { Skin::of(ui.ctx()).mint } else { MUTED };
                    line(ui, rect.left_center() + vec2(6., 0.), Align2::LEFT_CENTER, &format!("{}  ·  {}", row.name, row.artist), font(13., Weight::Plain), colour, rect.width() - 12.);
                    if let Some(page) = page.filter(|_| response.clicked()) {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                    }
                }
            });
        });
        ui.add_space(10.);
    }
    if count == 0 {
        words(ui, if app.import.is_some() { tr("Dopasowuję utwory…", "Matching songs…") } else { tr("Playlista jest pusta", "This playlist is empty") }, 14., Weight::Plain, MUTED);
        return;
    }
    show_rows(app, ui, Place::Playlist(uid));
}

fn player(app: &mut App, ui: &mut Ui) {
    heading(ui, tr("Odtwarzacz", "Player"));
    ui.add_space(16.);
    let song = app.player.current.clone();
    panel(ui, 18., |ui| {
        let start = ui.cursor().min;
        let art = Rect::from_min_size(start, vec2(104., 104.));
        let cover = song.as_ref().and_then(|s| app.covers.get(&s.image, 190));
        picture(ui, art, 20., cover, 0.3);
        pane(ui, art, Pane { radius: 20., film: 0., rim: 0.4, glow: 0.06, ..Default::default() });
        let (left, width) = (art.right() + 20., ui.available_width() - 124.);
        let (title, artist) = song.as_ref().map_or((tr("Wybierz utwór", "Choose a song"), ""), |s| (s.name.as_str(), artist(&s.artist)));
        line(ui, pos2(left, start.y + 4.), Align2::LEFT_TOP, title, font(23., Weight::Semi), INK, width);
        line(ui, pos2(left, start.y + 35.), Align2::LEFT_TOP, artist, font(14.5, Weight::Plain), MUTED, width);
        let add = button(tr("Dodaj do playlisty", "Add to playlist"), "AddCurrentButton").enabled(song.is_some());
        let place = Rect::from_min_size(pos2(left, start.y + 66.), vec2(add.width(ui), 36.));
        if add.at(ui, place).clicked()
            && let Some(song) = song.clone()
        {
            app.choose_list(song, place.left_bottom() + vec2(0., 5.));
        }
        ui.add_space(104.);
    });
    ui.add_space(14.);
    panel(ui, 20., |ui| equaliser(app, ui));
}

const STUDIO: [&str; 10] = ["31 Hz", "63 Hz", "125 Hz", "250 Hz", "500 Hz", "1 kHz", "2 kHz", "4 kHz", "8 kHz", "16 kHz"];

fn equaliser(app: &mut App, ui: &mut Ui) {
    let skin = Skin::of(ui.ctx());
    title_row(ui, tr("Korektor dźwięku", "Equalizer"), |ui, rect| {
        let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(rect.right_top() - vec2(48., -4.), vec2(48., 28.))));
        if switch(&mut child, app.library.eq, "EqOn", tr("Korektor dźwięku", "Equalizer")) {
            app.library.eq = !app.library.eq;
            app.player.tune(&app.library);
            app.save();
        }
    });
    ui.add_space(8.);
    let studio = app.library.studio;
    wrap(ui, 7., |ui| {
        for (text, id, mode) in [(tr("Klasyczny", "Classic"), "ClassicMode", false), ("Studio C", "StudioMode", true)] {
            if button(text, id).height(33.).primary(studio == mode).show(ui).clicked() {
                (app.library.studio, app.library.eq, app.band) = (mode, true, 0);
                app.preset.clear();
                app.player.tune(&app.library);
                app.save();
            }
        }
    });
    // A click above may have changed it, and the curves differ in length.
    let studio = app.library.studio;
    ui.add_space(8.);
    note(
        ui,
        if studio {
            tr("10 niezależnych pasm · Wzorzec C łagodzi górę i podkreśla wyższy bas. Wyzeruj ustawia wszystkie pasma na 0 dB.", "10 separate bands · Reference C softens the treble and lifts the upper bass. Reset sets every band to 0 dB.")
        } else {
            tr("6 pasm · Wybierz Studio C, żeby porównać brzmienie. Oba tryby pamiętają własne ustawienia.", "6 bands · Choose Studio C to compare the sound. Each mode remembers its own settings.")
        },
    );
    ui.add_space(12.);
    let classic = ["60 Hz", "150 Hz", "400 Hz", "1 kHz", tr("2,4 kHz", "2.4 kHz"), "15 kHz"];
    let names: &[&str] = if studio { &STUDIO } else { &classic };
    let presets: Vec<(String, Vec<f64>)> = app
        .built_in()
        .into_iter()
        .map(|(n, g)| (n.to_owned(), g))
        .chain(app.library.custom_presets().iter().map(|(n, g)| (n.clone(), g.clone())))
        .filter(|p| p.1.len() == names.len())
        .collect();
    let active = presets.iter().find(|p| p.1 == app.library.active_gains()).map(|p| p.0.clone());
    wrap(ui, 6., |ui| {
        for (n, (name, gains)) in presets.iter().enumerate() {
            let id = format!("{}{n}", if studio { "StudioPreset" } else { "EqPreset" });
            if button(name, &id).height(31.).primary(active.as_ref() == Some(name)).show(ui).clicked() {
                app.library.eq = true;
                app.preset = name.clone();
                app.set_gains(gains.clone(), true);
            }
        }
    });
    ui.add_space(10.);

    let range = if studio { 20. } else { 12. };
    let count = names.len();
    let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 196.), Sense::hover());
    let canvas = Rect::from_min_max(area.min + vec2(0., 20.), area.max - vec2(0., 22.));
    let response = ui.interact(canvas, ui.scope_id().with("curve"), if app.library.eq { Sense::click_and_drag() } else { Sense::hover() });
    name(ui, &response, Role::Slider, "EqCanvas", tr("Pasmo korektora. Strzałki w lewo i w prawo wybierają pasmo, w górę i w dół zmieniają poziom.", "Equalizer band. Left and right arrows choose a band, up and down arrows change its level."));
    let x = |band: usize| canvas.left() + canvas.width() * (band as f32 + 0.5) / count as f32;
    let y = |gain: f64| canvas.top() + 8. + ((range - gain) / (2. * range)) as f32 * (canvas.height() - 16.);
    let mut gains = app.library.active_gains().to_vec();
    let round = |g: f64| if studio { (g * 10.).round() / 10. } else { g.round() }.clamp(-range, range);
    let mut save = response.drag_stopped() || response.clicked();
    if response.is_pointer_button_down_on() || response.dragged() {
        if let Some(at) = response.interact_pointer_pos() {
            if ui.input(|i| i.pointer.any_pressed()) {
                app.band = (((at.x - canvas.left()) / canvas.width() * count as f32) as usize).min(count - 1);
                response.request_focus();
            }
            gains[app.band] = round(range - ((at.y - canvas.top() - 8.) / (canvas.height() - 16.)) as f64 * 2. * range);
        }
    } else if response.has_focus() {
        ui.memory_mut(|m| m.set_focus_lock_filter(response.id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() }));
        let presses = |key| ui.input(|i| i.num_presses(key)) as i32;
        app.band = (app.band as i32 + presses(Key::ArrowRight) - presses(Key::ArrowLeft)).clamp(0, count as i32 - 1) as usize;
        let step = presses(Key::ArrowUp) - presses(Key::ArrowDown);
        if step != 0 {
            gains[app.band] = round(gains[app.band] + step as f64);
            save = true;
        }
    }
    if gains != app.library.active_gains() || save {
        app.set_gains(gains.clone(), save);
    }
    let dim = ease(ui.ctx(), response.id.with("on"), app.library.eq) * 0.65 + 0.35;
    let painter = ui.painter();
    painter.hline(canvas.x_range(), y(0.), Stroke::new(1., LINE));
    for band in 0..count {
        painter.vline(x(band), canvas.shrink(4.).y_range(), Stroke::new(1., LINE.gamma_multiply(0.7)));
    }
    // The curve flows to a new preset instead of jumping.
    let points: Vec<egui::Pos2> = (0..count).map(|i| pos2(x(i), y(spring(ui.ctx(), response.id.with((studio, i)), gains[i] as f32, 26., 0.8).0 as f64))).collect();
    let mut curve = vec![points[0]];
    for pair in points.windows(2) {
        let middle = (pair[0].x + pair[1].x) / 2.;
        let shape = egui::epaint::CubicBezierShape::from_points_stroke([pair[0], pos2(middle, pair[0].y), pos2(middle, pair[1].y), pair[1]], false, Color32::TRANSPARENT, Stroke::NONE);
        curve.extend((1..=18).map(|i| shape.sample(i as f32 / 18.)));
    }
    let mut fill = egui::Mesh::default();
    for (i, point) in curve.iter().enumerate() {
        let strength = 0.42 * (1. - (point.y - canvas.top()) / canvas.height()).clamp(0.1, 1.) * dim * ui.opacity();
        fill.colored_vertex(*point, skin.mint.gamma_multiply(strength));
        fill.colored_vertex(pos2(point.x, canvas.bottom()), Color32::TRANSPARENT);
        if i > 0 {
            let n = i as u32 * 2;
            fill.add_triangle(n - 2, n - 1, n);
            fill.add_triangle(n - 1, n, n + 1);
        }
    }
    painter.add(fill);
    painter.add(gradient_stroke(curve, 3., skin.mint.gamma_multiply(dim)));
    for (band, point) in points.iter().enumerate() {
        let chosen = app.band == band && (response.has_focus() || response.dragged());
        let size = spring(ui.ctx(), response.id.with(("dot", band)), if chosen { 20. } else { 13. }, 28., 0.6).0;
        let dot = Rect::from_center_size(*point, vec2(size, size));
        pane(ui, dot, Pane { radius: size / 2., film: 0., tint: rgba(if chosen { Color32::WHITE } else { skin.mint }, 0.97), rim: 0.6, shadow: 0.2, opacity: dim, glow: 0., ..Default::default() });
        line(ui, pos2(point.x, area.bottom()), Align2::CENTER_BOTTOM, names[band], font(if studio { 11.5 } else { 12.5 }, Weight::Plain), INK, 70.);
    }
    let edge = |text: String, at: egui::Pos2, align| line(ui, at, align, &text, font(11.5, Weight::Plain), MUTED, 60.);
    edge(format!("+{range} dB"), area.left_top(), Align2::LEFT_TOP);
    let value = if response.has_focus() || response.dragged() {
        {
        let gain = format!("{:+} dB", gains[app.band]).replace("+0 dB", "0 dB").replace('.', tr(",", "."));
        format!("{} · {gain}", names[app.band])
    }
    } else if !app.preset.is_empty() && active.is_some() {
        app.preset.clone()
    } else {
        active.unwrap_or_else(|| tr("Ręcznie", "Custom").into())
    };
    line(ui, area.right_top(), Align2::RIGHT_TOP, &value, font(13.5, Weight::Semi), skin.mint, 260.);
    ui.add_space(14.);
    title_row(ui, "", |ui, rect| {
        let save = button(tr("Zapisz preset", "Save preset"), "SavePreset").lead(icon::PLUS);
        if save.width(ui) > 0. {
            let w = save.width(ui);
            if save.at(ui, Rect::from_min_size(rect.min, vec2(w, 36.))).clicked() {
                app.ask(Dialog::Prompt { title: tr("Zapisz preset", "Save preset"), hint: tr("Nazwa ustawienia", "Preset name"), text: String::new(), then: Then::Preset });
            }
        }
        let reset = button(tr("Wyzeruj", "Reset"), "ResetEqButton").kind(Kind::Quiet);
        let w = reset.width(ui);
        if reset.at(ui, Rect::from_min_size(pos2(rect.right() - w, rect.top()), vec2(w, 36.))).clicked() {
            app.preset.clear();
            app.set_gains(vec![0.; count], true);
        }
    });
}

fn stats(app: &mut App, ui: &mut Ui) {
    let skin = Skin::of(ui.ctx());
    heading(ui, tr("Statystyki", "Stats"));
    ui.add_space(16.);
    let total = app.stats.total;
    panel(ui, 22., |ui| {
        words(ui, tr("Czas słuchania", "Listening time"), 13., Weight::Plain, MUTED);
        let minutes = if total > 0 && total < 60000 {
            "<1".into()
        } else {
            let digits = (total / 60000).to_string();
            let mut text = String::new();
            for (i, c) in digits.chars().enumerate() {
                if i > 0 && (digits.len() - i) % 3 == 0 {
                    text.push_str(tr("\u{a0}", ","));
                }
                text.push(c);
            }
            text
        };
        let at = ui.cursor().min;
        let size = line(ui, at, Align2::LEFT_TOP, &minutes, font(56., Weight::Bold), skin.mint, ui.available_width() - 60.);
        line(ui, pos2(at.x + size.x + 9., at.y + size.y - 13.), Align2::LEFT_BOTTOM, "min", font(23., Weight::Plain), skin.mint, 60.);
        ui.add_space(size.y);
        words(ui, &if total == 0 { tr("Od pierwszego odtworzenia w tej wersji", "Since the first playback in this version").into() } else { trf!("Łącznie  ·  {}", "Total  ·  {}", clock(total)) }, 13., Weight::Plain, MUTED);
    });
    ui.add_space(14.);
    let top = app.stats.top(6);
    panel(ui, 22., |ui| {
        let start = ui.cursor().min;
        let art = Rect::from_min_size(start, vec2(112., 112.));
        let best = top.first();
        picture(ui, art, 20., best.and_then(|b| app.covers.get(&b.image, 300)), 0.34);
        pane(ui, art, Pane { radius: 20., film: 0., rim: 0.4, glow: 0.06, ..Default::default() });
        let (left, width) = (art.right() + 22., ui.available_width() - 134.);
        line(ui, pos2(left, start.y + 6.), Align2::LEFT_TOP, tr("Najdłużej słuchany utwór", "Your top song"), font(13., Weight::Plain), MUTED, width);
        line(ui, pos2(left, start.y + 27.), Align2::LEFT_TOP, best.map_or(tr("Jeszcze tu cicho", "Quiet so far"), |b| &b.name), font(23., Weight::Semi), INK, width);
        line(ui, pos2(left, start.y + 58.), Align2::LEFT_TOP, best.map_or("", |b| artist(&b.artist)), font(15., Weight::Plain), skin.mint, width);
        let time = best.map_or(tr("Włącz muzykę, a pojawi się tu Twój faworyt.", "Play some music and your favorite will show up here.").into(), |b| trf!("Czas słuchania  ·  {}", "Listening time  ·  {}", clock(b.ms)));
        line(ui, pos2(left, start.y + 86.), Align2::LEFT_TOP, &time, font(13., Weight::Plain), MUTED, width);
        ui.add_space(112.);
    });
    if top.len() > 1 {
        ui.add_space(14.);
        panel(ui, 22., |ui| {
            title(ui, tr("Najczęściej słuchane", "Most played"));
            ui.add_space(10.);
            let most = top[0].ms.max(1) as f32;
            for (place, entry) in top.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
                let y = rect.center().y;
                line(ui, pos2(rect.left() + 4., y), Align2::LEFT_CENTER, &(place + 1).to_string(), font(14., Weight::Semi), skin.mint, 24.);
                let art = Rect::from_center_size(pos2(rect.left() + 48., y), vec2(34., 34.));
                picture(ui, art, 9., app.covers.get(&entry.image, 96), 0.4);
                let width = rect.width() - 170.;
                line(ui, pos2(rect.left() + 78., y - 5.), Align2::LEFT_CENTER, &format!("{}  ·  {}", entry.name, artist(&entry.artist)), font(13.5, Weight::Semi), INK, width);
                let bar = Rect::from_min_size(pos2(rect.left() + 78., y + 9.), vec2(width, 4.));
                ui.painter().rect_filled(bar, 2., Color32::from_white_alpha(18));
                let part = (entry.ms as f32 / most).clamp(0.01, 1.);
                ui.painter().rect_filled(Rect::from_min_size(bar.min, vec2(width * part, 4.)), 2., skin.mint.gamma_multiply(0.85));
                line(ui, pos2(rect.right() - 2., y), Align2::RIGHT_CENTER, &clock(entry.ms), font(12.5, Weight::Plain), MUTED, 80.);
            }
        });
    }
    ui.add_space(12.);
    note(
        ui,
        if app.stats.unreadable || app.disk.failed() {
            tr("Nie udało się odczytać lub zapisać danych na dysku.", "Could not read or write data on the disk.")
        } else {
            tr("Statystyki obejmują słuchanie na tym komputerze. Liczy się tylko dźwięk, który naprawdę zagrał.", "Stats cover listening on this computer. Only sound that really played counts.")
        },
    );
}

/// A setting with a switch at the right end.
fn setting(ui: &mut Ui, on: bool, id: &str, title: &str, about: &str) -> bool {
    let top = ui.cursor().min;
    let width = ui.available_width();
    line(ui, top + vec2(0., 4.), Align2::LEFT_TOP, title, font(14., Weight::Semi), INK, width - 60.);
    let mut child = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(top.x + width - 48., top.y), vec2(48., 28.))));
    let changed = switch(&mut child, on, id, title);
    ui.add_space(26.);
    if !about.is_empty() {
        let galley = layout(ui.ctx(), about, font(12.5, Weight::Plain), MUTED, width - 70., usize::MAX);
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, MUTED);
    }
    ui.add_space(12.);
    changed
}

/// The label is in both languages, so that it can be found in the wrong one.
fn languages(app: &mut App, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
    line(ui, rect.left_center(), Align2::LEFT_CENTER, "Język · Language", font(14., Weight::Semi), INK, 195.);
    let mut right = rect.right();
    for (code, id, text) in [("en", "LanguageEn", "English"), ("pl", "LanguagePl", "Polski"), ("", "LanguageAuto", tr("Jak w systemie", "Same as system"))] {
        let choice = button(text, id).height(33.).primary(app.library.language == code);
        let width = choice.width(ui);
        if choice.at(ui, Rect::from_min_size(pos2(right - width, rect.center().y - 16.5), vec2(width, 33.))).clicked() {
            app.set_language(code);
        }
        right -= width + 7.;
    }
}

fn settings(app: &mut App, ui: &mut Ui) {
    heading(ui, tr("Ustawienia", "Settings"));
    ui.add_space(16.);
    panel(ui, 20., |ui| {
        title_row(ui, tr("Wygląd", "Appearance"), |ui, rect| {
            let look = button(tr("Przywróć domyślny wygląd", "Reset appearance"), "LookReset");
            let w = look.width(ui);
            if look.at(ui, Rect::from_min_size(pos2(rect.right() - w, rect.top()), vec2(w, 36.))).clicked() {
                app.reset_look();
            }
        });
        ui.add_space(10.);
        languages(app, ui);
        ui.add_space(12.);
        if setting(ui, app.library.look.mono, "LookMono", tr("Tryb czarno-biały", "Black and white mode"), tr("Cały program razem z okładkami w odcieniach szarości, na głębszej czerni.", "The whole app, covers included, in shades of gray on a deeper black.")) {
            app.library.look.mono = !app.library.look.mono;
            app.look_changed(true);
        }
        if setting(ui, app.library.look.auto, "LookAuto", tr("Kolor tła z okładki", "Backdrop color from the cover"), "") {
            app.library.look.auto = !app.library.look.auto;
            app.look_changed(true);
        }
        if setting(ui, app.library.look.follow, "LookFollow", tr("Światło podąża za kursorem", "Light follows the pointer"), tr("Krawędzie szkła rozświetlają się od strony wskaźnika, a pełny ekran lekko pulsuje z muzyką.", "The edges of the glass light up on the side of the pointer, and the full screen gently pulses with the music.")) {
            app.library.look.follow = !app.library.look.follow;
            app.look_changed(false);
        }
        let look = app.library.look.clone();
        for (id, text, value, most, track) in [
            ("LookAccent", tr("Akcent", "Accent"), look.accent, 360, Track::Hue),
            ("LookTint", tr("Odcień tła", "Backdrop hue"), look.tint, 360, Track::Hue),
            ("LookColour", tr("Nasycenie", "Saturation"), look.colour, 100, Track::Level),
            ("LookLight", tr("Jasność", "Brightness"), look.light, 100, Track::Level),
            ("LookGlass", tr("Szkło: przejrzyste – matowe", "Glass: clear – frosted"), look.glass, 100, Track::Level),
        ] {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
            line(ui, rect.left_center(), Align2::LEFT_CENTER, text, font(14., Weight::Plain), INK, 195.);
            let unit = if most > 100 { "°" } else { "%" };
            line(ui, rect.right_center(), Align2::RIGHT_CENTER, &format!("{value}{unit}"), font(12.5, Weight::Plain), MUTED, 50.);
            let bar = Rect::from_min_max(pos2(rect.left() + 196., rect.top()), pos2(rect.right() - 48., rect.bottom()));
            let useful = !look.mono || !matches!(id, "LookAccent" | "LookTint" | "LookColour");
            let slid = slider(ui, bar, value as f32 / most as f32, 1. / most as f32, track, id, text, useful);
            if let Some(to) = slid.to {
                let value = (to * most as f32).round() as i32;
                let look = &mut app.library.look;
                match id {
                    "LookAccent" => look.accent = value,
                    "LookTint" => (look.tint, look.auto) = (value, false),
                    "LookColour" => look.colour = value,
                    "LookLight" => look.light = value,
                    _ => look.glass = value,
                }
                app.look_changed(!matches!(id, "LookAccent" | "LookGlass"));
            }
        }
        ui.add_space(8.);
        note(ui, tr("F11: cały program na pełnym ekranie  ·  F: okładka na pełnym ekranie  ·  Esc: wyjście  ·  Spacja: odtwarzanie  ·  Ctrl+F: szukanie", "F11: whole app in full screen  ·  F: cover in full screen  ·  Esc: leave  ·  Space: play or pause  ·  Ctrl+F: search"));
    });
    ui.add_space(14.);
    panel(ui, 20., |ui| {
        title(ui, tr("Odtwarzanie", "Playback"));
        ui.add_space(14.);
        let quality = if app.library.data_saver { tr("Oszczędna · cel 96 kb/s", "Saving · target 96 kb/s") } else { tr("Najwyższa dostępna jakość", "Highest available quality") };
        let now = if app.player.label.is_empty() { String::new() } else { format!("{}   ·   ", app.player.label) };
        if setting(ui, app.library.data_saver, "DataSaver", tr("Oszczędzaj dane", "Save data"), &trf!("{quality}\n{now}Zmiana od następnego uruchomienia utworu", "{quality}\n{now}Takes effect when the next song starts")) {
            app.library.data_saver = !app.library.data_saver;
            app.player.set_saver(app.library.data_saver);
            app.save();
        }
        let about = tr("Dopasowuje poziom kolejnych utworów podczas odtwarzania. Pierwsze sekundy mogą się różnić.", "Matches the level of each song while it plays. The first seconds may differ.");
        if setting(ui, app.library.normalize, "NormalizeVolume", tr("Wyrównuj głośność", "Even out volume"), about) {
            app.library.normalize = !app.library.normalize;
            app.player.tune(&app.library);
            app.save();
        }
    });
    ui.add_space(14.);
    panel(ui, 20., |ui| {
        title(ui, "Discord");
        ui.add_space(14.);
        let about = tr("Pokaż na swoim profilu tytuł, wykonawcę, okładkę i czas utworu. Wystarczy uruchomiony Discord na tym komputerze.", "Show the title, artist, cover and time of the song on your profile. All you need is Discord running on this computer.");
        if setting(ui, app.library.discord_enabled, "ShareDiscord", tr("Pokazuj, czego słucham", "Show what I'm listening to"), about) {
            let on = !app.library.discord_enabled;
            app.share_discord(on);
        }
        let status = show(app.discord_note);
        let mint = Skin::of(ui.ctx()).mint;
        let label = words(ui, status, 13.5, Weight::Semi, mint);
        name(ui, &label, Role::Label, "DiscordStatus", status);
    });
    ui.add_space(12.);
    note(ui, concat!("Lunora ", env!("CARGO_PKG_VERSION")));
}
