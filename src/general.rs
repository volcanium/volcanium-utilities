//! Page « Général » : thème, lancement avec Windows, raccourci du bureau.

use naui_winui3::Microsoft::UI::Xaml::Controls::{
    Button, ComboBox, ContentDialog, SelectionChangedEventHandler, ToggleSwitch,
};
use naui_winui3::Microsoft::UI::Xaml::{ElementTheme, FrameworkElement, RoutedEventHandler};
use windows_core::{Interface, Result, HSTRING};

use crate::{appsettings, shortcut, xaml};

/// Applique le thème choisi à toute l'interface (0 Windows, 1 clair, 2 sombre).
pub fn apply_theme(root: &FrameworkElement, theme: u8) -> Result<()> {
    root.SetRequestedTheme(match theme {
        1 => ElementTheme::Light,
        2 => ElementTheme::Dark,
        _ => ElementTheme::Default,
    })
}

pub fn page() -> Result<FrameworkElement> {
    let settings = appsettings::load();
    let page: FrameworkElement = crate::load(&xaml::general_page(
        settings.theme.min(2) as usize,
        appsettings::startup_enabled(),
        shortcut::exists(),
    ))?;

    let theme: ComboBox = page.FindName(&HSTRING::from("gn_theme"))?.cast()?;
    let theme_for_handler = theme.clone();
    theme.SelectionChanged(&SelectionChangedEventHandler::new(move |_, _| {
        if let Ok(index) = u8::try_from(theme_for_handler.SelectedIndex()?) {
            let mut s = appsettings::load();
            s.theme = index;
            appsettings::save(&s);
            let root = crate::with_state(|s| s.root.clone());
            apply_theme(&root, index)?;
        }
        Ok(())
    }))?;

    let startup: ToggleSwitch = page.FindName(&HSTRING::from("gn_startup"))?.cast()?;
    startup.Toggled(&RoutedEventHandler::new(|sender, _| {
        let Some(sender) = sender.as_ref() else { return Ok(()) };
        appsettings::set_startup(sender.cast::<ToggleSwitch>()?.IsOn()?);
        Ok(())
    }))?;

    let desktop: ToggleSwitch = page.FindName(&HSTRING::from("gn_shortcut"))?.cast()?;
    desktop.Toggled(&RoutedEventHandler::new(|sender, _| {
        let Some(sender) = sender.as_ref() else { return Ok(()) };
        if sender.cast::<ToggleSwitch>()?.IsOn()? {
            let _ = shortcut::create();
        } else {
            shortcut::remove();
        }
        Ok(())
    }))?;
    Ok(page)
}

/// Au tout premier lancement, demande si l'on veut un raccourci sur le bureau. Ne pose
/// la question qu'une fois, jamais quand l'application démarre avec Windows.
pub fn first_run_prompt(root: &FrameworkElement) -> Result<()> {
    let mut settings = appsettings::load();
    if settings.first_run_done || crate::started_in_background() {
        return Ok(());
    }
    settings.first_run_done = true;
    appsettings::save(&settings);

    let dialog: ContentDialog = crate::load(&xaml::shortcut_dialog())?;
    dialog.SetXamlRoot(&root.XamlRoot()?)?;
    crate::match_theme(&dialog)?;
    let content = dialog.cast::<FrameworkElement>()?;

    let no: Button = content.FindName(&HSTRING::from("sc_no"))?.cast()?;
    {
        let dialog = dialog.clone();
        no.Click(&RoutedEventHandler::new(move |_, _| dialog.Hide()))?;
    }
    let yes: Button = content.FindName(&HSTRING::from("sc_yes"))?.cast()?;
    {
        let dialog = dialog.clone();
        yes.Click(&RoutedEventHandler::new(move |_, _| {
            let _ = shortcut::create();
            dialog.Hide()
        }))?;
    }
    let _ = dialog.ShowAsync()?;
    Ok(())
}
