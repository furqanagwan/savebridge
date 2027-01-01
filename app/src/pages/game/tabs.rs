//! What is under the tabs of a game's page.

use std::path::PathBuf;

use gpui::{
    App, ClickEvent, Context, Div, IntoElement, ParentElement, Pixels, Role, SharedString, Styled, Toggled, Window, div,
    prelude::*, px, rgb,
};

use super::{GamePage, SaveRow, Store};
use crate::{
    controls::{
        Button, Expander, Notice, NoticeBar, Select, Severity, Switch, body, caption, check_box, chip, focus_target, label,
        mono, panel, placeholder_rows, row, soft, strong, subheading,
    },
    pages::{community, empty, profile},
    services::{
        desktop,
        library::Game,
        models::{SaveFolder, StoreLocation, size_text},
    },
    shell::{self, Section},
    theme::{self, icon},
};

/// The width of the column with a save's name.
const KEY_WIDTH: Pixels = px(290.);

impl GamePage {
    // ---- saves -------------------------------------------------------------------------

    pub(super) fn saves_tab(&self, game: &Game, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let missing = [Store::Xbox, Store::Steam].into_iter().filter_map(|target| {
            let readiness = self.readiness(target).filter(|readiness| !readiness.ready)?;
            let title = format!("{} → {} needs something first", target.other().name(), target.name());
            let notice = Notice::new(Severity::Info, title, readiness.steps());
            Some(NoticeBar::new(format!("into {}", target.id()), notice))
        });
        let note = game.info.note.clone().filter(|note| !note.is_empty());
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.account_row(cx))
            .children(note.map(|note| NoticeBar::new("note", Notice::new(Severity::Info, "Good to know", note))))
            .when(self.one_folder, |tab| {
                let text = "The Steam and Xbox versions use the same folder, so both already see every save here. \
                            To add a save from somewhere else, import it.";
                tab.child(NoticeBar::new("one folder", Notice::new(Severity::Info, "Nothing to copy", text)))
            })
            .children(missing)
            .child(self.save_table(window, cx))
            .children(game.info.consoles().map(|consoles| {
                Expander::new(format!("{consoles} saves"), playstation_help())
            }))
            .child(Expander::new("Options", self.options(cx)))
            .child(Expander::new("Details", self.details_view()))
    }

    fn account_row(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let accounts = &self.accounts;
        let steam = Select::new(
            "steam account",
            "Steam account",
            accounts.steam.iter().map(|account| account.label()),
            self.steam_account,
            cx.processor(|page: &mut Self, index: usize, _, cx| {
                page.steam_account = Some(index);
                page.read_saves(false, cx);
            }),
        );
        let me = self.xbox.read(cx).profile().cloned();
        let profile_name = |xuid: u64| match &me {
            Some(me) if me.xuid == xuid.to_string() => format!("{} ({xuid})", me.gamertag),
            _ => format!("Profile {xuid}"),
        };
        let xbox = Select::new(
            "xbox account",
            "Xbox profile",
            accounts.xbox.iter().map(|account| profile_name(account.xuid)),
            self.xbox_account,
            cx.processor(|page: &mut Self, index: usize, _, cx| {
                page.xbox_account = Some(index);
                page.read_saves(false, cx);
            }),
        );
        let idle = self.working.is_none();
        div()
            .flex()
            .gap_4()
            .child(
                steam
                    .header()
                    .placeholder(if accounts.steam_per_pc { "Saves are per PC" } else { "No Steam account found" })
                    .disabled(!idle || accounts.steam.len() < 2),
            )
            .child(
                xbox.header()
                    .placeholder(match accounts.xbox_per_pc {
                        true => "Saves are per PC",
                        false => "Start the Xbox version once on your profile",
                    })
                    .disabled(!idle || accounts.xbox.len() < 2),
            )
    }

    fn save_table(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        /// More rows than this scroll inside the table, so that what follows stays near.
        const MOST: usize = 9;
        let hint = match (self.rows.len(), self.selected.len()) {
            (0, _) if self.reading.is_some() => "Reading saves…".to_string(),
            (0, _) => "No saves in either store yet. Import one, or play the game and save once.".into(),
            (_, 0) => "Pick saves to copy only those. With none picked, the game's usual set is copied.".into(),
            (_, count) => format!("{count} picked"),
        };
        let all_or_none = if self.selected.is_empty() { "Pick all" } else { "Clear" };
        let pick = Button::new("pick all").label(all_or_none).small().quiet().on_click(cx.listener(|page, _, _, cx| {
            page.selected = match page.selected.is_empty() {
                true => page.rows.iter().map(|row| row.key.clone()).collect(),
                false => Default::default(),
            };
            cx.notify();
        }));
        let rows: Vec<_> =
            self.rows.iter().enumerate().map(|(index, row)| self.save_row(index, row, window, cx)).collect();
        let many = rows.len() > MOST;
        // The scroll bar needs some room at the side.
        let margin = if many { px(16.) } else { px(0.) };
        let head = div()
            .flex()
            .gap_4()
            .pl_4()
            .pr(px(16.) + margin)
            .pb_2()
            .child(div().flex_none().w(px(20.)))
            .child(strong("Save").flex_none().w(KEY_WIDTH))
            .child(strong("Steam").flex_1())
            .child(strong("Xbox").flex_1());
        let list = div().flex().flex_col().gap(px(2.)).pr(margin).children(rows);
        panel()
            .p_4()
            .gap_1()
            .when(!self.rows.is_empty(), |table| {
                table.child(head).child(match many {
                    true => div().h(px(400.)).child(self.table.show("saves", list)),
                    false => list,
                })
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .pt_2()
                    .min_h(px(36.))
                    .child(soft(hint))
                    .when(!self.rows.is_empty(), |line| line.child(pick)),
            )
    }

    fn save_row(&self, index: usize, save: &SaveRow, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let picked = self.selected.contains(&save.key);
        let newer = save.newer();
        let cell = |store: Store| {
            let cell = div().flex().items_center().gap_2().flex_1().min_w_0();
            match save.copy(store) {
                None => cell.child(soft("—")),
                Some(info) if newer == Some(store.other()) => cell.child(soft(info.text.clone()).min_w_0()),
                Some(info) => cell
                    .child(label(info.text.clone()).min_w_0())
                    .when(newer == Some(store), |cell| cell.child(chip("Newer", theme::GREEN))),
            }
        };
        let spoken = |store: Store| match save.copy(store) {
            None => "none".to_string(),
            Some(info) => format!("{}{}", info.text, if newer == Some(store) { ", newer" } else { "" }),
        };
        let entry = div()
            .id(("save", index))
            .role(Role::CheckBox)
            .aria_label(format!("{}, Steam: {}, Xbox: {}", save.key, spoken(Store::Steam), spoken(Store::Xbox)))
            .aria_toggled(if picked { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap_4()
            .px_4()
            .py(px(10.))
            .min_h(px(42.))
            .rounded(theme::RADIUS)
            .cursor_pointer()
            .when(picked, |row| row.bg(theme::white(0.06)))
            .hover(|style| style.bg(theme::white(0.08)))
            .child(check_box(picked))
            .child(mono(save.key.clone()).flex_none().w(KEY_WIDTH).truncate())
            .child(cell(Store::Steam))
            .child(cell(Store::Xbox))
            .on_click({
                let key = save.key.clone();
                cx.listener(move |page, _: &ClickEvent, _, cx| {
                    if !page.selected.remove(&key) {
                        page.selected.insert(key.clone());
                    }
                    cx.notify();
                })
            });
        focus_target(entry, ("save", index), window, cx)
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        let optional = Switch::new(
            "optional saves",
            "Also copy optional saves",
            self.optional,
            cx.processor(|page: &mut Self, on: bool, _, cx| {
                page.optional = on;
                cx.notify();
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(strong("Also copy optional saves"))
                            .child(caption("Settings and profile, which most games keep separately")),
                    )
                    .child(optional),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .max_w(px(420.))
                    .child(strong("Move slots while copying"))
                    .child(self.slots.clone()),
            )
    }

    fn details_view(&self) -> Div {
        let text = self.details.clone();
        let copy = Button::new("copy details").label("Copy").icon(icon::COPY).small().on_click({
            let text = text.clone();
            move |_, _, cx| desktop::copy(text.to_string(), cx)
        });
        div().flex().flex_col().gap_3().child(mono(text)).child(div().flex().child(copy))
    }

    // ---- community saves ----------------------------------------------------------------

    pub(super) fn community_tab(&self, game: &Game, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_2();
        if let Some(saves) = &self.community.value {
            if saves.is_empty() {
                let text = format!("Nobody has shared a {} save yet. Yours could be the first.", game.info.name);
                list = list.child(empty(text));
            }
            for (index, save) in saves.iter().enumerate() {
                let button = |target: Store, cx: &mut Context<Self>| {
                    let id = save.id.to_string();
                    Button::new(format!("{} into {}", save.id, target.id()))
                        .label(format!("Import into {}", target.name()))
                        .disabled(self.working.is_some())
                        .on_click(cx.listener(move |page, _, window, cx| {
                            page.import_shared(id.clone(), target, window, cx);
                        }))
                };
                let buttons = div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap_2()
                    .child(button(Store::Xbox, cx).primary())
                    .child(button(Store::Steam, cx));
                list = list.child(
                    row()
                        .id(("shared save", index))
                        .child(community::description(save, false).flex_1().min_w_0())
                        .child(buttons),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_8()
                    .child(
                        body(
                            "Saves that other players shared. You see what changes before anything is written, and \
                             your own saves are backed up first.",
                        )
                        .min_w_0()
                        .max_w(px(760.)),
                    )
                    .child(div().flex_none().child(community::share_button("share"))),
            )
            .children(self.community.error.clone().map(|error| {
                NoticeBar::new("community error", Notice::error("Couldn't load community saves", error))
            }))
            .when(self.community.busy() && self.community.value.is_none(), |tab| tab.child(placeholder_rows(3, px(110.))))
            .child(list)
    }

    // ---- save locations -------------------------------------------------------------------

    pub(super) fn locations_tab(&self, game: &Game) -> Div {
        let Some(location) = &game.location else { return placeholder_rows(2, px(200.)) };
        let (steam, xbox) = (&location.steam, &location.xbox);
        let steam_note = match steam.per_pc {
            true => "This game keeps one set of Steam saves for the whole PC.",
            false => "Steam keeps a folder for each Steam account. Steam Cloud uploads it when the game closes.",
        };
        let xbox_note = match (xbox.per_pc, xbox.saves.is_empty()) {
            (true, _) => "The Xbox version writes plain files on this PC, which don't upload to the Xbox cloud.",
            (false, true) => "No Xbox save folder yet. Start the Xbox version once while signed in, and save.",
            (false, false) => {
                "One folder for each Xbox profile. The Xbox app uploads it while the game runs, so start the game \
                 online after a copy."
            }
        };
        div()
            .flex()
            .items_start()
            .gap_4()
            .child(location_card(Store::Steam, steam, steam_note))
            .child(location_card(Store::Xbox, xbox, xbox_note))
    }

    // ---- achievements ------------------------------------------------------------------------

    pub(super) fn achievements_tab(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let tab = div().flex().flex_col().gap_4();
        let about = Expander::new("Achievements and copied saves", soft(profile::ABOUT_ACHIEVEMENTS));
        if self.xbox.read(cx).session().is_none() {
            let sign_in = Button::new("go to sign in")
                .label("Sign in to Xbox")
                .primary()
                .on_click(|_, window, cx| shell::open(Section::Profile, window, cx));
            return tab
                .child(body("Sign in to see your achievements in this game, and which ones a copied save can still unlock."))
                .child(div().flex().child(sign_in))
                .child(about);
        }
        if let Some(error) = self.played.error.clone() {
            let notice = Notice::error("Couldn't load the achievements", error);
            return tab.child(NoticeBar::new("achievements error", notice)).child(about);
        }
        let Some(played) = self.played.value.clone() else { return tab.child(placeholder_rows(6, px(88.))) };
        let Some(title) = &played.title else {
            return tab.child(empty("You haven't played the Xbox version yet.")).child(about);
        };
        let rows = played.achievements.iter().enumerate();
        let rows: Vec<Div> =
            rows.map(|(index, achievement)| profile::achievement_row(index, achievement, window, cx)).collect();
        tab.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(subheading(title.progress_text()))
                .child(body(profile::kinds(&played.achievements))),
        )
        .child(about)
        .child(div().flex().flex_col().children(rows))
    }

    // ---- backups --------------------------------------------------------------------------------

    pub(super) fn backups_tab(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_2();
        if let Some(backups) = &self.backups.value {
            if backups.is_empty() {
                list = list.child(empty("No backups for this game yet."));
            }
            for (index, backup) in backups.iter().enumerate() {
                let title = format!("{} saves · {}", backup.store().name(), backup.time);
                let restore = Button::new(format!("restore {}", backup.name))
                    .label("Restore")
                    .name(format!("Restore {title}"))
                    .disabled(self.working.is_some())
                    .on_click({
                        let backup = backup.clone();
                        cx.listener(move |page, _, window, cx| page.restore(&backup, window, cx))
                    });
                list = list.child(
                    row()
                        .id(("backup", index))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .flex_1()
                                .min_w_0()
                                .child(strong(title))
                                .child(caption(size_text(backup.size))),
                        )
                        .child(restore),
                );
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(body(
                "Made before every write. Restoring one backs up the current saves first, so you can undo that too.",
            ))
            .children(
                self.backups.error.clone().map(|error| {
                    NoticeBar::new("backups error", Notice::error("Couldn't list backups", error))
                }),
            )
            .when(self.backups.busy() && self.backups.value.is_none(), |tab| tab.child(placeholder_rows(3, px(70.))))
            .child(list)
    }
}

fn playstation_help() -> Div {
    let part = |title: &'static str, text: &'static str| {
        div().flex().flex_col().gap_1().max_w(px(820.)).child(strong(title)).child(soft(text))
    };
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(part(
            "From PlayStation",
            "Export the save decrypted with a save tool on the console: Garlic SaveMgr or Flan Saves on PS5, Apollo Save \
             Tool on PS4. They need a jailbroken console. Then choose Import a save and pick the folder or ZIP.",
        ))
        .child(part(
            "To PlayStation",
            "Choose Copy to PlayStation and pick such an export of this game. Your saves go into a copy of it, for the \
             save tool to put back on the console. Only saves that the console itself has made can be filled.",
        ))
        .child(part(
            "This is new",
            "The files are converted the way others have documented them, but nobody has confirmed yet that the game \
             loads them. Keep your export, and please report on GitHub how it went.",
        ))
}

/// Where one store has the game and its saves.
fn location_card(store: Store, location: &StoreLocation, note: &'static str) -> Div {
    let installed = if location.installed { "Installed" } else { "Not installed" };
    let place = match (&location.install_dir, location.installed) {
        (Some(folder), _) => folder.clone(),
        (None, true) => "In a folder that Windows protects".into(),
        (None, false) => "Not on this PC".into(),
    };
    let color = if store == Store::Xbox { theme::GREEN } else { theme::CONTROL_HOVER };
    let mut card = panel()
        .flex_1()
        .min_w_0()
        .p_5()
        .gap_4()
        .child(div().flex().items_center().gap_3().child(chip(store.name(), color)).child(strong(installed)))
        .child(path_line(
            format!("{} game folder", store.name()),
            div().child(caption("Game folder")).child(label_text(place)),
            location.install_dir.as_ref(),
        ));
    for folder in &location.saves {
        card = card.child(save_folder(store, folder));
    }
    let note = location.error.clone().unwrap_or(note.into());
    card.child(caption(note))
}

fn label_text(text: SharedString) -> Div {
    soft(text).text_color(rgb(theme::TEXT))
}

fn save_folder(store: Store, folder: &SaveFolder) -> Div {
    let mut text = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(strong(folder.who()))
        .child(caption(folder.summary()))
        .child(mono(folder.path.clone()).text_color(rgb(theme::TEXT_MUTED)));
    for extra in &folder.extra {
        text = text.child(caption(format!("+ {}: {}", extra.kind, extra.path)));
    }
    path_line(format!("{} save folder {}", store.name(), folder.account), text, Some(&folder.path))
}

/// Text about a folder, with buttons to open it and to copy its path.
fn path_line(name: String, text: Div, path: Option<&SharedString>) -> Div {
    let buttons = path.map(|path| {
        let (folder, copied) = (PathBuf::from(path.as_ref()), path.clone());
        div()
            .flex()
            .flex_none()
            .gap_1()
            .child(
                Button::new(format!("open {name}"))
                    .icon(icon::OPEN_FOLDER)
                    .name(format!("Open the {name}"))
                    .quiet()
                    .on_click(move |_, _, cx: &mut App| desktop::open_folder(&folder, cx)),
            )
            .child(
                Button::new(format!("copy {name}"))
                    .icon(icon::COPY)
                    .name("Copy the path")
                    .quiet()
                    .on_click(move |_, _, cx: &mut App| desktop::copy(copied.to_string(), cx)),
            )
    });
    div().flex().items_center().gap_3().child(text.flex_1().min_w_0()).children(buttons)
}
