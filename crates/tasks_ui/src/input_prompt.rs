use std::sync::Arc;

use editor::Editor;
use futures::channel::oneshot;
use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Task, WeakEntity,
    Window, rems,
};
use picker::{Picker, PickerDelegate};
use task::PickStringOption;
use ui::{HighlightedLabel, ListItem, ListItemSpacing, prelude::*};
use util::ResultExt;
use workspace::{ModalView, Workspace};

pub fn prompt_text_input(
    title: SharedString,
    description: SharedString,
    default: Option<String>,
    password: bool,
    workspace: WeakEntity<Workspace>,
    cx: &mut gpui::AsyncWindowContext,
) -> Task<Option<String>> {
    #[cfg(any(test, feature = "test-support"))]
    if let Some(value) = test_support::respond(
        title.as_ref(),
        PromptKindForOverride::Text { password },
        default.clone(),
        Vec::new(),
    ) {
        return Task::ready(value);
    }

    cx.spawn(async move |cx| {
        let (tx, rx) = oneshot::channel();
        workspace
            .update_in(cx, |workspace, window, cx| {
                workspace.toggle_modal(window, cx, |window, cx| {
                    TextInputPrompt::new(title, description, default, password, tx, window, cx)
                })
            })
            .ok();
        rx.await.ok().flatten()
    })
}

pub fn prompt_pick(
    title: SharedString,
    description: SharedString,
    default: Option<String>,
    options: Vec<PickStringOption>,
    workspace: WeakEntity<Workspace>,
    cx: &mut gpui::AsyncWindowContext,
) -> Task<Option<String>> {
    if options.is_empty() {
        return Task::ready(None);
    }

    #[cfg(any(test, feature = "test-support"))]
    if let Some(value) = test_support::respond(
        title.as_ref(),
        PromptKindForOverride::Pick,
        default.clone(),
        options.clone(),
    ) {
        return Task::ready(value);
    }

    cx.spawn(async move |cx| {
        let (tx, rx) = oneshot::channel();
        let selected_index = default
            .as_deref()
            .and_then(|default| options.iter().position(|option| option.value() == default))
            .unwrap_or(0);
        let delegate = PickInputPromptDelegate::new(description, options, selected_index, tx);
        workspace
            .update_in(cx, |workspace, window, cx| {
                workspace.toggle_modal(window, cx, |window, cx| {
                    PickInputPrompt::new(title, delegate, window, cx)
                })
            })
            .ok();
        rx.await.ok().flatten()
    })
}

struct TextInputPrompt {
    title: SharedString,
    description: SharedString,
    editor: Entity<Editor>,
    tx: Option<oneshot::Sender<Option<String>>>,
}

impl TextInputPrompt {
    fn new(
        title: SharedString,
        description: SharedString,
        default: Option<String>,
        password: bool,
        tx: oneshot::Sender<Option<String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = Editor::single_line(window, cx);
            editor.set_masked(password, cx);
            if let Some(default) = default {
                editor.set_text(default, window, cx);
            }
            editor
        });
        Self {
            title,
            description,
            editor,
            tx: Some(tx),
        }
    }

    fn cancel(&mut self, _: &menu::Cancel, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tx) = self.tx.take() {
            tx.send(None).ok();
        }
        cx.emit(DismissEvent);
    }

    fn confirm(&mut self, _: &menu::Confirm, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tx) = self.tx.take() {
            let text = self.editor.read(cx).text(cx);
            tx.send(Some(text)).ok();
        }
        cx.emit(DismissEvent);
    }
}

impl EventEmitter<DismissEvent> for TextInputPrompt {}
impl ModalView for TextInputPrompt {}
impl Focusable for TextInputPrompt {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.editor.focus_handle(cx)
    }
}

impl Render for TextInputPrompt {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .key_context("VsCodeInputPrompt")
            .on_action(cx.listener(Self::cancel))
            .on_action(cx.listener(Self::confirm))
            .elevation_2(cx)
            .w(rems(34.))
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().colors().border_variant)
                    .child(Label::new(self.title.clone()).size(LabelSize::Small)),
            )
            .child(
                v_flex()
                    .gap_2()
                    .p_3()
                    .bg(cx.theme().colors().editor_background)
                    .child(Label::new(self.description.clone()).size(LabelSize::Small))
                    .child(self.editor.clone()),
            )
    }
}

struct PickInputPrompt {
    title: SharedString,
    picker: Entity<Picker<PickInputPromptDelegate>>,
    _subscription: Subscription,
}

impl PickInputPrompt {
    fn new(
        title: SharedString,
        delegate: PickInputPromptDelegate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let picker = cx.new(|cx| Picker::uniform_list(delegate, window, cx));
        let _subscription = cx.subscribe(&picker, |_, _, _, cx| cx.emit(DismissEvent));
        Self {
            title,
            picker,
            _subscription,
        }
    }
}

impl EventEmitter<DismissEvent> for PickInputPrompt {}
impl ModalView for PickInputPrompt {}
impl Focusable for PickInputPrompt {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl Render for PickInputPrompt {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .w(rems(34.))
            .child(
                h_flex()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().colors().border_variant)
                    .child(Label::new(self.title.clone()).size(LabelSize::Small)),
            )
            .child(self.picker.clone())
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                this.picker.update(cx, |this, cx| {
                    this.cancel(&Default::default(), window, cx);
                })
            }))
    }
}

struct PickInputPromptDelegate {
    prompt: Arc<str>,
    options: Vec<PickStringOption>,
    matches: Vec<fuzzy::StringMatch>,
    selected_index: usize,
    tx: Option<oneshot::Sender<Option<String>>>,
}

impl PickInputPromptDelegate {
    fn new(
        prompt: SharedString,
        options: Vec<PickStringOption>,
        selected_index: usize,
        tx: oneshot::Sender<Option<String>>,
    ) -> Self {
        Self {
            prompt: prompt.to_string().into(),
            options,
            matches: Vec::new(),
            selected_index,
            tx: Some(tx),
        }
    }
}

impl PickerDelegate for PickInputPromptDelegate {
    type ListItem = ListItem;

    fn placeholder_text(&self, _window: &mut Window, _cx: &mut App) -> Arc<str> {
        self.prompt.clone()
    }

    fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn selected_index(&self) -> usize {
        self.selected_index
    }

    fn set_selected_index(
        &mut self,
        ix: usize,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) {
        self.selected_index = ix;
    }

    fn update_matches(
        &mut self,
        query: String,
        window: &mut Window,
        cx: &mut Context<Picker<Self>>,
    ) -> Task<()> {
        cx.spawn_in(window, async move |picker, cx| {
            let Some((options, selected_index)) = picker
                .read_with(cx, |picker, _| {
                    (
                        picker.delegate.options.clone(),
                        picker.delegate.selected_index,
                    )
                })
                .log_err()
            else {
                return;
            };
            let candidates = options
                .iter()
                .enumerate()
                .map(|(ix, option)| fuzzy::StringMatchCandidate::new(ix, option.label()))
                .collect::<Vec<_>>();
            let matches = if query.is_empty() {
                candidates
                    .into_iter()
                    .enumerate()
                    .map(|(index, candidate)| fuzzy::StringMatch {
                        candidate_id: index,
                        string: candidate.string,
                        positions: Vec::new(),
                        score: 0.0,
                    })
                    .collect()
            } else {
                fuzzy::match_strings(
                    &candidates,
                    &query,
                    true,
                    true,
                    10000,
                    &Default::default(),
                    cx.background_executor().clone(),
                )
                .await
            };
            picker
                .update(cx, |picker, _| {
                    picker.delegate.matches = matches;
                    if picker.delegate.matches.is_empty() {
                        picker.delegate.selected_index = 0;
                    } else if query.is_empty() {
                        picker.delegate.selected_index =
                            selected_index.min(picker.delegate.matches.len() - 1);
                    } else {
                        picker.delegate.selected_index = picker
                            .delegate
                            .selected_index
                            .min(picker.delegate.matches.len() - 1);
                    }
                })
                .log_err();
        })
    }

    fn confirm(&mut self, _: bool, _window: &mut Window, cx: &mut Context<Picker<Self>>) {
        let value = self
            .matches
            .get(self.selected_index)
            .and_then(|match_| self.options.get(match_.candidate_id))
            .map(|option| option.value().to_owned());
        if let Some(tx) = self.tx.take() {
            tx.send(value).ok();
        }
        cx.emit(DismissEvent);
    }

    fn dismissed(&mut self, _: &mut Window, cx: &mut Context<Picker<Self>>) {
        if let Some(tx) = self.tx.take() {
            tx.send(None).ok();
        }
        cx.emit(DismissEvent);
    }

    fn render_match(
        &self,
        ix: usize,
        selected: bool,
        _window: &mut Window,
        _cx: &mut Context<Picker<Self>>,
    ) -> Option<Self::ListItem> {
        let hit = self.matches.get(ix)?;
        let shortened_option = util::truncate_and_trailoff(&hit.string, 70);
        let highlights = hit
            .positions
            .iter()
            .filter(|&&index| index < 70)
            .copied()
            .collect::<Vec<_>>();
        Some(
            ListItem::new(format!("vscode-input-prompt-{ix}"))
                .inset(true)
                .spacing(ListItemSpacing::Sparse)
                .toggle_state(selected)
                .child(HighlightedLabel::new(shortened_option, highlights)),
        )
    }
}

#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Debug, PartialEq, Eq)]
enum PromptKindForOverride {
    Text { password: bool },
    Pick,
}

#[cfg(any(test, feature = "test-support"))]
pub mod test_support {
    use std::sync::{Arc, OnceLock};

    use parking_lot::Mutex;
    use task::PickStringOption;

    use super::PromptKindForOverride;

    pub type Responder = dyn Fn(&PromptRequest) -> Option<String> + Send + Sync;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct PromptRequest {
        pub id: String,
        pub kind: PromptKind,
        pub default: Option<String>,
        pub options: Vec<PickStringOption>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum PromptKind {
        Text { password: bool },
        Pick,
    }

    pub struct ResponderGuard {
        previous: Option<Arc<Responder>>,
    }

    impl Drop for ResponderGuard {
        fn drop(&mut self) {
            *responder().lock() = self.previous.take();
        }
    }

    pub fn install(
        responder: impl Fn(&PromptRequest) -> Option<String> + Send + Sync + 'static,
    ) -> ResponderGuard {
        let mut slot = responder().lock();
        let previous = slot.replace(Arc::new(responder));
        ResponderGuard { previous }
    }

    pub fn set_responder(responder: Option<Arc<Responder>>) {
        *self::responder().lock() = responder;
    }

    pub fn record_prompts() -> Arc<Mutex<Vec<PromptRequest>>> {
        let prompts = Arc::new(Mutex::new(Vec::new()));
        let prompts_for_responder = prompts.clone();
        set_responder(Some(Arc::new(move |request| {
            prompts_for_responder.lock().push(request.clone());
            None
        })));
        prompts
    }

    pub(super) fn respond(
        title: &str,
        kind: PromptKindForOverride,
        default: Option<String>,
        options: Vec<PickStringOption>,
    ) -> Option<Option<String>> {
        let id = title.strip_prefix("Input: ").unwrap_or(title).to_string();
        let request = PromptRequest {
            id,
            kind: match kind {
                PromptKindForOverride::Text { password } => PromptKind::Text { password },
                PromptKindForOverride::Pick => PromptKind::Pick,
            },
            default,
            options,
        };
        responder()
            .lock()
            .as_ref()
            .map(|responder| responder(&request))
    }

    fn responder() -> &'static Mutex<Option<Arc<Responder>>> {
        static RESPONDER: OnceLock<Mutex<Option<Arc<Responder>>>> = OnceLock::new();
        RESPONDER.get_or_init(|| Mutex::new(None))
    }
}
