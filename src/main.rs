#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod png;
mod appicon;
mod ailog;
mod anchor;
mod appsettings;
mod clock_widget;
mod corrector;
mod general;
mod package;
mod frost;
mod hotkey;
mod llm;
mod overlay;
mod secrets;
mod shortcut;
mod tray;
mod uxmenu;
mod widgets;
mod xaml;

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use naui_winui3::bootstrap::{PackageDependency, Version};
use naui_winui3::Microsoft::UI::Xaml::Controls::{
    ContentControl, NavigationView, NavigationViewItem, NavigationViewSelectionChangedEventArgs,
    XamlControlsResources,
};
use naui_winui3::Microsoft::UI::Xaml::Markup::XamlReader;
use naui_winui3::Microsoft::UI::Xaml::Media::MicaBackdrop;
use naui_winui3::Microsoft::UI::Xaml::{
    Application, ApplicationInitializationCallback, FrameworkElement, ResourceDictionary, RoutedEventHandler, UIElement,
    Window,
};
use naui_winui3::Microsoft::UI::Xaml::{
    IApplicationFactory, IApplicationFactory_Vtbl, IApplicationOverrides, IApplicationOverrides_Impl,
    LaunchActivatedEventArgs,
};
use naui_winui3::Microsoft::UI::Xaml::Markup::{IXamlMetadataProvider, IXamlMetadataProvider_Impl, IXamlType, XmlnsDefinition};
use naui_winui3::Microsoft::UI::Xaml::XamlTypeInfo::XamlControlsXamlMetaDataProvider;
use naui_winui3::Windows::UI::Xaml::Interop::TypeName;
use naui_winui3::{init_apartment, ApartmentType, ChildClass, Compose, CreateInstanceFn};
use windows::Foundation::TypedEventHandler;
use windows_core::imp::WeakRefCount;
use windows_core::{implement, IInspectable, IInspectable_Vtbl, Interface, Ref, Result, HSTRING};

thread_local! {
    // L'état vit sur le thread d'interface (les gestionnaires y sont toujours appelés).
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

struct State {
    /// Racine de l'interface (thème, barre de titre).
    root: FrameworkElement,
    host: ContentControl,
    /// Éléments du menu qui sont des pages, dans l'ordre de `xaml::nav_tags()`.
    items: Vec<IInspectable>,
}

/// Lancé par Windows au démarrage de la session : on reste dans la zone de notification.
static BACKGROUND: AtomicBool = AtomicBool::new(false);

/// L'application a été lancée en arrière-plan (démarrage de Windows).
pub(crate) fn started_in_background() -> bool {
    BACKGROUND.load(Ordering::SeqCst)
}

/// Charge un fragment XAML.
pub(crate) fn load<T: Interface>(xaml: &str) -> Result<T> {
    XamlReader::Load(&HSTRING::from(xaml))?.cast()
}

/// Une modale vit dans une couche à part de l'interface : elle ne reprend pas le thème choisi
/// dans l'application (elle suivrait celui de Windows). On lui applique celui de la fenêtre.
pub(crate) fn match_theme(dialog: &naui_winui3::Microsoft::UI::Xaml::Controls::ContentDialog) -> Result<()> {
    let theme = with_state(|s| s.root.clone()).RequestedTheme()?;
    dialog.cast::<FrameworkElement>()?.SetRequestedTheme(theme)
}

pub(crate) fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(s.borrow_mut().as_mut().expect("état initialisé")))
}

fn build_window() -> Result<Window> {
    // Ressources : styles WinUI 3 par défaut, puis couleurs Volcanium par-dessus.
    let volcanium: ResourceDictionary = load(&xaml::volcanium_resources())?;
    volcanium.MergedDictionaries()?.Append(&XamlControlsResources::new()?)?;
    Application::Current()?.SetResources(&volcanium)?;

    let root: FrameworkElement = load(&xaml::shell())?;
    let nav: NavigationView = root.FindName(&HSTRING::from("Nav"))?.cast()?;
    let host: ContentControl = root.FindName(&HSTRING::from("Host"))?.cast()?;
    let title_bar: UIElement = root.FindName(&HSTRING::from("AppTitleBar"))?.cast()?;
    general::apply_theme(&root, appsettings::load().theme)?;

    let window = Window::new()?;
    // Taille, limites et fermeture dans la zone de notification : voir `tray`.
    if let Ok(native) = window.cast::<naui_winui3::IWindowNative>() {
        if let Ok(hwnd) = unsafe { native.WindowHandle() } {
            tray::attach_main_window(hwnd);
        }
    }
    window.SetTitle(&HSTRING::from("Volcanium Utilities"))?;
    window.SetSystemBackdrop(&MicaBackdrop::new()?)?;
    window.SetContent(&root)?;
    // Barre de titre WinUI 3 : le contenu s'étend dessous et la barre devient la zone de glisser.
    window.SetExtendsContentIntoTitleBar(true)?;
    window.SetTitleBar(&title_bar)?;
    // Au tout premier lancement : proposer un raccourci sur le bureau.
    let root_for_prompt = root.clone();
    root.Loaded(&RoutedEventHandler::new(move |_, _| general::first_run_prompt(&root_for_prompt)))?;

    // Les pages du menu (sans les titres de groupe), puis celles du bas du menu.
    let mut items: Vec<IInspectable> = Vec::new();
    for list in [nav.MenuItems()?, nav.FooterMenuItems()?] {
        for i in 0..list.Size()? {
            let item = list.GetAt(i)?;
            if item.cast::<NavigationViewItem>().is_ok() {
                items.push(item);
            }
        }
    }
    let first = items[0].clone();
    STATE.with(|s| *s.borrow_mut() = Some(State { root: root.clone(), host, items }));

    nav.SelectionChanged(&TypedEventHandler::<NavigationView, NavigationViewSelectionChangedEventArgs>::new(
        move |_, args| {
            let Some(args) = args.as_ref() else { return Ok(()) };
            let selected = args.SelectedItem()?;
            let index = with_state(|s| s.items.iter().position(|i| *i == selected));
            if let Some(tag) = index.and_then(|i| xaml::nav_tags().get(i).copied()) {
                show_page(tag)?;
            }
            Ok(())
        },
    ))?;

    // Première page : le premier utilitaire.
    nav.SetSelectedItem(&first)?;
    if !BACKGROUND.load(Ordering::SeqCst) {
        window.Activate()?;
    }
    Ok(window)
}

/// Affiche la page demandée dans la zone de contenu.
pub(crate) fn show_page(tag: &str) -> Result<()> {
    let page: FrameworkElement = match tag {
        "corrector" => corrector::page(&corrector::TOOLS[0])?,
        "reformulator" => corrector::page(&corrector::TOOLS[1])?,
        "summarizer" => corrector::page(&corrector::TOOLS[2])?,
        "widgets" => widgets::page()?,
        "ai" => ai::page()?,
        "ai-log" => ai::log_page()?,
        _ => general::page()?,
    };
    let host = with_state(|s| s.host.clone());
    host.SetContent(&page)
}

/// Notre sous-classe d'`Application` : WinUI 3 appelle `OnLaunched` au démarrage.
// Comme toute application WinUI 3, elle fournit les métadonnées XAML des contrôles
// de la bibliothèque (sans cela, `XamlControlsResources` et les types WinUI sont
// introuvables pour le chargeur XAML) : on délègue au fournisseur de WinUI.
#[implement(IApplicationOverrides, IXamlMetadataProvider)]
struct VolcaniumApp {
    provider: IXamlMetadataProvider,
}

impl IXamlMetadataProvider_Impl for VolcaniumApp_Impl {
    fn GetXamlType(&self, t: &TypeName) -> Result<IXamlType> {
        self.provider.GetXamlType(t)
    }
    fn GetXamlTypeByFullName(&self, full_name: &HSTRING) -> Result<IXamlType> {
        self.provider.GetXamlTypeByFullName(full_name)
    }
    fn GetXmlnsDefinitions(&self) -> Result<windows_core::Array<XmlnsDefinition>> {
        self.provider.GetXmlnsDefinitions()
    }
}

impl IApplicationOverrides_Impl for VolcaniumApp_Impl {
    fn OnLaunched(&self, _args: Ref<'_, LaunchActivatedEventArgs>) -> Result<()> {
        overlay::start();
        corrector::init();
        tray::start();
        clock_widget::start();
        // La fenêtre doit vivre tant que la boucle de messages tourne.
        match build_window() {
            Ok(w) => std::mem::forget(w),
            Err(e) => {
                eprintln!("Erreur au démarrage : {e}");
                return Err(e);
            }
        }
        Ok(())
    }
}

impl ChildClass for VolcaniumApp {
    type BaseType = Application;
    type FactoryInterface = IApplicationFactory;

    fn create_interface_fn(vtable: &IApplicationFactory_Vtbl) -> CreateInstanceFn {
        vtable.CreateInstance
    }
    fn identity_vtable(outer: &mut VolcaniumApp_Impl) -> &mut &'static IInspectable_Vtbl {
        &mut outer.identity
    }
    fn ref_count(outer: &VolcaniumApp_Impl) -> &WeakRefCount {
        &outer.count
    }
    fn into_outer(self) -> VolcaniumApp_Impl {
        self.into_outer()
    }
}

fn main() -> Result<()> {
    // Utilisé par la construction du paquet MSIX : écrit les images puis quitte, sans interface.
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--export-assets") {
        let ok = args.get(i + 1).is_some_and(|dir| appicon::export_assets(std::path::Path::new(dir)).is_ok());
        std::process::exit(if ok { 0 } else { 1 });
    }
    uxmenu::init();
    // En arrière-plan quand Windows nous lance au démarrage de la session : par l'argument
    // `--background` (hors paquet) ou par la tâche de démarrage du paquet MSIX.
    BACKGROUND.store(
        std::env::args().any(|a| a == "--background") || package::launched_by_startup_task(),
        Ordering::SeqCst,
    );
    // Paquet MSIX : le runtime Windows App SDK vient de la dépendance du manifeste. Sinon on
    // rattache celui qui est installé (version la plus récente d'abord).
    let _runtime = if package::is_packaged() {
        None
    } else {
        Some(
            Version::ALL
                .iter()
                .find_map(|v| PackageDependency::initialize(*v).ok())
                .ok_or_else(|| windows_core::Error::new(
                    windows_core::HRESULT(-2147023728), // ERROR_NOT_FOUND
                    "Le runtime Windows App SDK est introuvable.",
                ))?,
        )
    };
    init_apartment(ApartmentType::SingleThreaded)?;

    Application::Start(&ApplicationInitializationCallback::new(|_| {
        // L'objet Application et la fenêtre doivent vivre tant que la boucle tourne.
        let app = Compose::compose(VolcaniumApp {
            provider: XamlControlsXamlMetaDataProvider::new()?.cast()?,
        })?;
        std::mem::forget(app);
        Ok(())
    }))?;
    Ok(())
}
