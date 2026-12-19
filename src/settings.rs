//! Settings, opened from the library: the folders to look for comics in.

use std::rc::Rc;

use dfui::taffy::AlignItems;
use dfui::widgets::{
    Styled, button, column, container, heading, icon, icon_button, page, row, scroll, text,
    text_input,
};
use dfui::{Element, EventCx, Handle, Role};

use crate::icons::Icons;
use crate::shelf::Shelf;

#[derive(Default)]
struct Draft {
    path: String,
    error: Option<String>,
}

fn add(shelf: &Shelf, cx: &mut EventCx, h: Handle<Draft>) {
    let shelf = shelf.clone();
    cx.update(h, move |d: &mut Draft| match shelf.add(&d.path) {
        Ok(()) => *d = Draft::default(),
        Err(e) => d.error = Some(e),
    });
}

pub fn view(shelf: Shelf, icons: Rc<Icons>, back: Rc<dyn Fn(&mut EventCx)>) -> Element {
    dfui::widgets::stateful(move |d: &Draft, h| -> Element {
        let rows: Vec<Element> = shelf
            .folders()
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let s = shelf.clone();
                let missing = !f.is_dir();
                let mut label = f.display().to_string();
                if missing {
                    label.push_str("  (not found)");
                }
                row([
                    text(label)
                        .size(16.0)
                        .color(if missing { Role::Muted } else { Role::Ink })
                        .grow(1.0)
                        .shrink(1.0)
                        .into(),
                    icon_button(&icons.remove)
                        .color(Role::Ink)
                        // The update rebuilds this screen from the new list.
                        .on_click(move |cx| {
                            s.remove(i);
                            cx.update(h, |_: &mut Draft| {});
                        })
                        .into(),
                ])
                .align(AlignItems::CENTER)
                .padding_xy(12.0, 4.0)
                .bg(Role::Surface)
                .radius(8.0)
                .into()
            })
            .collect();

        let (s1, s2) = (shelf.clone(), shelf.clone());
        let field = row([
            text_input(d.path.clone())
                .placeholder("Folder path, e.g. ~/Comics")
                .size(16.0)
                .on_change(move |cx, v| {
                    cx.update(h, move |d: &mut Draft| {
                        d.path = v;
                        d.error = None;
                    })
                })
                .on_submit(move |cx| add(&s1, cx, h))
                .grow(1.0)
                .into(),
            button(
                row([
                    icon(&icons.add_folder).color(Role::Ink).into(),
                    text("Add").color(Role::Ink).into(),
                ])
                .gap(8.0)
                .align(AlignItems::CENTER),
            )
            .color(Role::Surface)
            .on_click(move |cx| add(&s2, cx, h))
            .into(),
        ])
        .gap(8.0)
        .align(AlignItems::CENTER);

        let mut body = vec![
            text("Comic folders").size(18.0).color(Role::Ink).into(),
            text("Comics are looked for in these folders and their subfolders.")
                .size(14.0)
                .color(Role::Muted)
                .into(),
        ];
        if rows.is_empty() {
            body.push(text("No folders yet.").color(Role::Muted).into());
        }
        body.extend(rows);
        body.push(field.into());
        if let Some(e) = &d.error {
            body.push(text(e).size(14.0).color(dfui::Color::hex(0xe06c60)).into());
        }
        let n = shelf.books().len();
        let mut status = format!("{n} comic{} found.", if n == 1 { "" } else { "s" });
        if !shelf.persistent() {
            status.push_str(" Folders from the command line: changes last until you quit.");
        }
        body.push(text(status).size(14.0).color(Role::Muted).into());

        let b = back.clone();
        page(heading("Settings").color(Role::Ink))
            .back(move |cx| b(cx))
            .child(scroll(container(column(body).gap(10.0)).padding_xy(0.0, 8.0)).fill())
            .into()
    })
    .fill()
    .into()
}
