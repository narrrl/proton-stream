//! The self-hosted account's section of the shares page.
//!
//! The same forms as the Proton account's (`ui::account`), under a heading
//! that names the server rather than Proton, and a first step the Proton
//! account has no need of: which server. Its address is asked who it is
//! before any password is typed, so the viewer sees the server's own name,
//! and whether it is reached over plain http, before trusting it with one.

use pstr_core::Share;
use pstr_core::axion::ServerLabel;

use super::{Action as AxionAction, Event};
use crate::app::Action;
use crate::engine::AccountStatus;
use crate::theme;
use crate::ui;
use crate::ui::account::AccountPanel;

/// What the section holds between frames.
#[derive(Default)]
pub struct Panel {
    pub account: AccountPanel,
    /// The server address, as typed.
    pub address: String,
    /// The server the address answered as, or the one signed in to.
    pub server: Option<ServerLabel>,
    /// A probe is out.
    pub probing: bool,
    /// Why the address is not a server this app can use.
    pub probe_error: Option<String>,
}

impl Panel {
    /// Take one of the engine's events about the self-hosted account.
    pub fn take(&mut self, event: Event) {
        match event {
            Event::Probed(answer) => {
                self.probing = false;
                match answer {
                    Ok(server) => {
                        self.server = Some(server);
                        self.probe_error = None;
                    }
                    Err(error) => {
                        self.server = None;
                        self.probe_error = Some(error);
                    }
                }
            }
            Event::Account(status, server) => {
                if server.is_some() {
                    self.server = server;
                }
                if status == AccountStatus::SignedOut {
                    self.server = None;
                }
                self.account.set_status(status);
            }
            Event::SignInFailed(error) => self.account.refused(error),
            Event::Synced(report) => {
                self.account.sync_error = None;
                self.account.synced = Some((ui::account::unix_now(), report));
            }
            Event::SyncFailed(error) => self.account.sync_error = Some(error),
            Event::Places(places) => self.account.browser.places_arrived(places),
            Event::Folder { uid, entries } => self.account.browser.folder_arrived(uid, entries),
            Event::BrowseFailed(error) => self.account.browser.failed(error),
        }
    }

    /// What the server is called here: its own name, once known.
    fn name(&self) -> &str {
        self.server
            .as_ref()
            .map_or("your server", |server| server.name.as_str())
    }
}

/// The section: a heading naming the server, the sign-in steps or who is
/// signed in, and the browser for the server's folders.
pub fn section(ui: &mut egui::Ui, panel: &mut Panel, shares: &[Share], actions: &mut Vec<Action>) {
    ui.add_space(theme::space::XXL);
    let heading = match &panel.server {
        Some(server) => format!("{} · {}", server.name, server.host),
        None => "Self-hosted server".to_owned(),
    };
    ui::section(ui, &heading);
    ui.label(ui::muted(
        "Optional. An account on your own Axion server, kept apart from your Proton \
         account: its folders, settings and watch history sync through that server only.",
    ));
    ui.add_space(theme::space::L);

    let mut own = Vec::new();
    ui::account::card(ui, |ui| match panel.account.status.clone() {
        AccountStatus::Unknown => {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(14.0));
                ui.label(ui::muted("reading the stored session…"));
            });
        }
        AccountStatus::SignedOut => sign_in_form(ui, panel, &mut own),
        AccountStatus::SecondFactor => ui::account::code_form(ui, &mut panel.account, &mut own),
        AccountStatus::MailboxPassword => {
            ui::account::mailbox_form(ui, &mut panel.account, &mut own)
        }
        AccountStatus::VerifyInBrowser(url) => {
            ui::account::browser_verification_form(ui, &mut panel.account, &url, &mut own)
        }
        AccountStatus::SignedIn(username) => signed_in(ui, panel, &username, &mut own),
    });

    if matches!(panel.account.status, AccountStatus::SignedIn(_)) {
        ui.add_space(theme::space::XXL);
        ui::section(ui, &format!("Add from {}", panel.name()));
        let root = panel.name().to_owned();
        ui::account::drive_browser(
            ui,
            &mut panel.account.browser,
            shares,
            pstr_core::AccountKind::Axion,
            (&root, "Browse its folders"),
            &mut own,
        );
    }
    actions.extend(own.into_iter().map(translate));
}

/// The Proton account's forms push the Proton account's actions; here they
/// mean this account's.
fn translate(action: Action) -> Action {
    Action::Axion(match action {
        Action::SignIn { username, password } => AxionAction::SignIn { username, password },
        Action::SubmitSecondFactor(code) => AxionAction::SubmitSecondFactor(code),
        Action::SubmitMailboxPassword(password) => AxionAction::SubmitMailboxPassword(password),
        Action::CancelSignIn => AxionAction::CancelSignIn,
        Action::SignOut => AxionAction::SignOut,
        Action::BrowsePlaces => AxionAction::BrowsePlaces,
        Action::BrowseFolder(uid) => AxionAction::BrowseFolder(uid),
        Action::AddAccountFolder { name, uid } => AxionAction::AddFolder { name, uid },
        other => return other,
    })
}

fn sign_in_form(ui: &mut egui::Ui, panel: &mut Panel, actions: &mut Vec<Action>) {
    ui.label(ui::muted("Server address"));
    let field = ui.add(
        egui::TextEdit::singleline(&mut panel.address)
            .hint_text("https://drive.example.org")
            .desired_width(f32::INFINITY),
    );
    if field.changed() {
        panel.server = None;
        panel.probe_error = None;
    }
    let checked = field.lost_focus() || ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.add_space(theme::space::S);
    let ready = !panel.address.trim().is_empty() && !panel.probing;
    let wanted = ui
        .add_enabled_ui(ready && panel.server.is_none(), |ui| ui.button("Check"))
        .inner
        .clicked();
    if ready && panel.server.is_none() && panel.probe_error.is_none() && (wanted || checked) {
        panel.probing = true;
        actions.push(Action::Axion(AxionAction::Probe(
            panel.address.trim().to_owned(),
        )));
    }
    if panel.probing {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(14.0));
            ui.label(ui::muted("asking the server…"));
        });
    }
    if let Some(error) = &panel.probe_error {
        ui.label(theme::Role::Caption.rich(error).color(theme::danger()));
    }
    let Some(server) = panel.server.clone() else {
        return;
    };
    ui.label(egui::RichText::new(format!("{} · {}", server.name, server.host)).strong());
    if server.plaintext {
        ui.label(
            theme::Role::Caption
                .rich(
                    "Not encrypted in transit: your sign-in travels over plain http. Your \
                     files stay end-to-end encrypted.",
                )
                .color(theme::danger()),
        );
    }
    ui.add_space(theme::space::M);
    let account = &mut panel.account;
    ui.label(ui::muted("Email or username"));
    ui.add(egui::TextEdit::singleline(&mut account.username).desired_width(f32::INFINITY));
    ui.add_space(theme::space::M);
    ui.label(ui::muted("Password"));
    let field = ui.add(
        egui::TextEdit::singleline(&mut account.password)
            .password(true)
            .desired_width(f32::INFINITY),
    );
    ui.add_space(theme::space::L);
    ui::account::error_line(ui, account);
    let ready =
        !account.username.trim().is_empty() && !account.password.is_empty() && !account.busy;
    let submitted = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
    ui.horizontal(|ui| {
        let clicked = ui
            .add_enabled_ui(ready, |ui| {
                ui::accent_button(ui, &format!("Sign in to {}", server.name))
            })
            .inner
            .clicked();
        if ready && (clicked || submitted) {
            account.busy = true;
            account.error = None;
            actions.push(Action::SignIn {
                username: account.username.trim().to_owned(),
                password: account.password.clone(),
            });
        }
        ui::account::busy_line(ui, account, "signing in…");
    });
}

fn signed_in(ui: &mut egui::Ui, panel: &mut Panel, username: &str, actions: &mut Vec<Action>) {
    let name = panel.name().to_owned();
    let account = &mut panel.account;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "{}  {username}",
                    egui_phosphor::regular::USER_CIRCLE
                ))
                .strong(),
            );
            let status = match (&account.sync_error, &account.synced) {
                (Some(error), _) => format!("Did not sync: {error}"),
                (None, Some((at, report))) => {
                    ui::account::sync_line(*at, report, ui::account::unix_now())
                }
                (None, None) => format!("Library, settings and watch history sync through {name}"),
            };
            ui.label(ui::muted(status));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    egui::Button::new(format!("{}  Sign out", egui_phosphor::regular::SIGN_OUT))
                        .fill(theme::card_hover()),
                )
                .clicked()
            {
                actions.push(Action::SignOut);
            }
        });
    });
}

/// What a share row says about where a self-hosted share comes from.
pub fn describe(share: &Share, detail: &mut String) {
    if share.account() != pstr_core::AccountKind::Axion {
        return;
    }
    match (&share.folder, share.server.as_deref()) {
        (Some(_), _) => detail.push_str("  ·  from your server"),
        (None, Some(server)) => {
            let host = pstr_core::axion::Server::parse(server)
                .ok()
                .flatten()
                .map(|server| server.host().to_owned())
                .unwrap_or_else(|| server.to_owned());
            detail.push_str("  ·  on ");
            detail.push_str(&host);
        }
        (None, None) => {}
    }
}
