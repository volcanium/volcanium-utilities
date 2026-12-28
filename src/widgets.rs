//! Page « Widgets » : réglages du widget horloge du bureau.
//!
//! Chaque changement est enregistré puis le widget est rechargé : il se met à
//! jour tout de suite, sans redémarrer.

use naui_winui3::Microsoft::UI::Xaml::Controls::{Button, ComboBox, SelectionChangedEventHandler, ToggleSwitch};
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, RoutedEventHandler};
use windows_core::{Interface, Result, HSTRING};

use crate::appsettings;
use crate::clock_widget::{self, Settings};
use crate::xaml;

pub fn page() -> Result<FrameworkElement> {
    let s = clock_widget::load_settings();
    // L'option de la corbeille écrit dans le registre lu par l'explorateur : impossible depuis
    // le paquet MSIX du Store (registre virtualisé), elle n'est proposée que hors paquet.
    let bin_option = !crate::package::is_packaged();
    let bin_hidden = bin_option.then(appsettings::recycle_bin_hidden);
    let page: FrameworkElement = crate::load(&xaml::widgets_page(&s, bin_hidden))?;

    // La corbeille est un réglage de Windows, pas du widget : elle a son propre interrupteur.
    if bin_option {
        let bin: ToggleSwitch = find(&page, "wd_bin")?;
        bin.Toggled(&RoutedEventHandler::new(|sender, _| {
            let Some(sender) = sender.as_ref() else { return Ok(()) };
            appsettings::set_recycle_bin_hidden(sender.cast::<ToggleSwitch>()?.IsOn()?);
            Ok(())
        }))?;
    }
    toggle(&page, "wd_enabled", |s, v| s.enabled = v)?;
    toggle(&page, "wd_24h", |s, v| s.hour24 = v)?;
    toggle(&page, "wd_seconds", |s, v| s.seconds = v)?;
    toggle(&page, "wd_date", |s, v| s.show_date = v)?;
    toggle(&page, "wd_lock", |s, v| s.locked = v)?;
    toggle(&page, "wd_top", |s, v| s.on_top = v)?;
    combo(&page, "wd_datefmt", |s, i| s.date_format = i)?;
    combo(&page, "wd_size", |s, i| s.size = i)?;
    combo(&page, "wd_style", |s, i| s.style = i)?;

    let reset: Button = find(&page, "wd_reset")?;
    reset.Click(&RoutedEventHandler::new(|_, _| {
        clock_widget::reset_position();
        Ok(())
    }))?;
    Ok(page)
}

/// Un interrupteur qui modifie un réglage et recharge le widget.
fn toggle(page: &FrameworkElement, name: &str, apply: fn(&mut Settings, bool)) -> Result<()> {
    let t: ToggleSwitch = find(page, name)?;
    t.Toggled(&RoutedEventHandler::new(move |sender, _| {
        let Some(sender) = sender.as_ref() else { return Ok(()) };
        let on = sender.cast::<ToggleSwitch>()?.IsOn()?;
        let mut s = clock_widget::load_settings();
        apply(&mut s, on);
        clock_widget::save_settings(&s);
        clock_widget::reload();
        Ok(())
    }))?;
    Ok(())
}

/// Une liste déroulante qui modifie un réglage (indice de l'option) et recharge le widget.
fn combo(page: &FrameworkElement, name: &str, apply: fn(&mut Settings, u8)) -> Result<()> {
    let c: ComboBox = find(page, name)?;
    let c_for_handler = c.clone();
    c.SelectionChanged(&SelectionChangedEventHandler::new(move |_, _| {
        if let Ok(index) = u8::try_from(c_for_handler.SelectedIndex()?) {
            let mut s = clock_widget::load_settings();
            apply(&mut s, index);
            clock_widget::save_settings(&s);
            clock_widget::reload();
        }
        Ok(())
    }))?;
    Ok(())
}

fn find<T: Interface>(page: &FrameworkElement, name: &str) -> Result<T> {
    page.FindName(&HSTRING::from(name))?.cast()
}
