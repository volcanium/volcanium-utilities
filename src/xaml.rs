//! Le XAML de l'interface, sous forme de texte chargé avec `XamlReader`.
//!
//! WinUI 3 compile normalement le XAML à la construction ; depuis Rust, il n'y
//! a pas de compilateur XAML, on le charge donc à l'exécution. Cela donne
//! exactement les mêmes contrôles et les mêmes styles que PowerToys.
//!
//! Principe de mise en page, comme dans Paramètres de Windows 11 : une colonne
//! de largeur limitée, des réglages regroupés dans une seule carte (une ligne
//! par réglage, séparées par un filet), et rien d'autre.

const NS: &str = r#"xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation" xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml""#;

/// Largeur maximale de la colonne de contenu, en pixels.
const CONTENT_WIDTH: u32 = 760;

/// Échappe une valeur d'attribut ou de texte XML.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Couleurs Volcanium, appliquées en surchargeant les ressources de thème de
/// WinUI 3 : les contrôles restent les contrôles natifs, seule la teinte change.
pub fn volcanium_resources() -> String {
    format!(
        r##"<ResourceDictionary {NS}>
  <Color x:Key="SystemAccentColor">#FF714D</Color>
  <Color x:Key="SystemAccentColorLight1">#FF8A6B</Color>
  <Color x:Key="SystemAccentColorLight2">#FF714D</Color>
  <Color x:Key="SystemAccentColorLight3">#FFA088</Color>
  <Color x:Key="SystemAccentColorDark1">#FF714D</Color>
  <Color x:Key="SystemAccentColorDark2">#E25A37</Color>
  <Color x:Key="SystemAccentColorDark3">#C0472A</Color>
  <ResourceDictionary.ThemeDictionaries>
    <ResourceDictionary x:Key="Dark">
      <SolidColorBrush x:Key="CardBackgroundFillColorDefaultBrush" Color="#CC161617"/>
      <SolidColorBrush x:Key="CardStrokeColorDefaultBrush" Color="#14FFFFFF"/>
    </ResourceDictionary>
    <ResourceDictionary x:Key="Light">
      <SolidColorBrush x:Key="CardBackgroundFillColorDefaultBrush" Color="#CCFFFFFF"/>
      <SolidColorBrush x:Key="CardStrokeColorDefaultBrush" Color="#1A1C1B1A"/>
    </ResourceDictionary>
  </ResourceDictionary.ThemeDictionaries>
</ResourceDictionary>"##
    )
}

// ------------------------------------------------------------------ navigation

/// Une page : (identifiant, libellé, glyphe Segoe Fluent Icons).
pub type NavEntry = (&'static str, &'static str, &'static str);

/// Pages regroupées par thème : (titre du groupe, pages).
pub const SECTIONS: [(&str, &[NavEntry]); 3] = [
    ("Texte", &[("corrector", "Correcteur", "&#xE8D2;"), ("reformulator", "Reformulateur", "&#xE8AB;"), ("summarizer", "Résumeur", "&#xE8FD;")]),
    ("Personnalisation", &[("widgets", "Bureau", "&#xE823;")]),
    ("Intelligence artificielle", &[("ai", "Mes IA", "&#xE99A;"), ("ai-log", "Journal", "&#xE81C;")]),
];

/// Pages du bas du menu.
pub const FOOTER: [NavEntry; 1] = [("general", "Général", "&#xE713;")];

/// Identifiants des pages dans l'ordre d'affichage du menu : d'abord les
/// groupes, puis le bas du menu. Sert à retrouver la page d'un élément sélectionné.
pub fn nav_tags() -> Vec<&'static str> {
    SECTIONS.iter().flat_map(|(_, items)| items.iter()).chain(FOOTER.iter()).map(|e| e.0).collect()
}

fn nav_item(entry: &NavEntry) -> String {
    format!(
        r#"<NavigationViewItem Content="{label}"><NavigationViewItem.Icon><FontIcon Glyph="{glyph}"/></NavigationViewItem.Icon></NavigationViewItem>"#,
        label = esc(entry.1),
        glyph = entry.2,
    )
}

/// Coquille de l'application : barre de titre WinUI 3, puis un NavigationView
/// (comme Paramètres et PowerToys) avec une zone de contenu défilante.
pub fn shell() -> String {
    let mut items = String::new();
    for (title, entries) in SECTIONS {
        items.push_str(&format!(r#"<NavigationViewItemHeader Content="{}"/>"#, esc(title)));
        for entry in entries {
            items.push_str(&nav_item(entry));
        }
    }
    let footer: String = FOOTER.iter().map(nav_item).collect();
    let icon = crate::appicon::XAML;
    // La barre de titre est la zone de glisser ; les boutons système sont dessinés par Windows.
    format!(
        r##"<Grid {NS} x:Name="Root" RowDefinitions="Auto,*">
  <!-- Adaptatif : les marges du contenu se resserrent sous 900 px. Le menu reste toujours déployé. -->
  <VisualStateManager.VisualStateGroups>
    <VisualStateGroup>
      <VisualState x:Name="Wide">
        <VisualState.StateTriggers><AdaptiveTrigger MinWindowWidth="900"/></VisualState.StateTriggers>
      </VisualState>
      <VisualState x:Name="Narrow">
        <VisualState.StateTriggers><AdaptiveTrigger MinWindowWidth="0"/></VisualState.StateTriggers>
        <VisualState.Setters><Setter Target="Host.Padding" Value="20,4,20,28"/></VisualState.Setters>
      </VisualState>
    </VisualStateGroup>
  </VisualStateManager.VisualStateGroups>
  <Grid x:Name="AppTitleBar" Height="40" ColumnDefinitions="Auto,Auto,*">
    {icon}
    <TextBlock Grid.Column="1" Text="Volcanium Utilities" Style="{{ThemeResource CaptionTextBlockStyle}}"
               VerticalAlignment="Center" Margin="10,0,0,0"/>
  </Grid>
  <NavigationView Grid.Row="1" x:Name="Nav" PaneDisplayMode="Left" IsSettingsVisible="False"
      IsBackButtonVisible="Collapsed" IsPaneToggleButtonVisible="False" OpenPaneLength="240">
    <NavigationView.MenuItems>{items}</NavigationView.MenuItems>
    <NavigationView.FooterMenuItems>{footer}</NavigationView.FooterMenuItems>
    <ScrollViewer VerticalScrollBarVisibility="Auto">
      <ContentControl x:Name="Host" HorizontalContentAlignment="Stretch" Padding="40,8,40,40"/>
    </ScrollViewer>
  </NavigationView>
</Grid>"##
    )
}

// ------------------------------------------------------------ éléments de page

const CARD_OPEN: &str = r#"<Border Background="{ThemeResource CardBackgroundFillColorDefaultBrush}"
        BorderBrush="{ThemeResource CardStrokeColorDefaultBrush}" BorderThickness="1"
        CornerRadius="6" Padding="18,14">"#;

/// Page : titre, une phrase d'explication, puis le contenu, dans une colonne limitée.
fn page(title: &str, subtitle: &str, body: String) -> String {
    format!(
        r#"<StackPanel {NS} Spacing="8" MaxWidth="{CONTENT_WIDTH}" HorizontalAlignment="Stretch">
  <TextBlock Text="{title}" Style="{{ThemeResource TitleTextBlockStyle}}" Margin="0,0,0,2"/>
  <TextBlock Text="{subtitle}" Opacity="0.7" TextWrapping="Wrap" Margin="0,0,0,14"/>
  {body}
</StackPanel>"#,
        title = esc(title),
        subtitle = esc(subtitle),
    )
}

/// Une ligne de réglage : titre et description à gauche, contrôle à droite.
fn row(title: &str, description: &str, control: &str) -> String {
    let description = if description.is_empty() {
        String::new()
    } else {
        format!(
            r#"<TextBlock Text="{}" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7" TextWrapping="Wrap"/>"#,
            esc(description)
        )
    };
    format!(
        r#"<Grid ColumnDefinitions="*,Auto" Padding="18,14" MinHeight="64">
  <StackPanel VerticalAlignment="Center" Spacing="2">
    <TextBlock Text="{title}" TextWrapping="Wrap"/>
    {description}
  </StackPanel>
  <ContentPresenter Grid.Column="1" VerticalAlignment="Center" Margin="24,0,0,0">{control}</ContentPresenter>
</Grid>"#,
        title = esc(title),
    )
}

fn toggle(name: &str, on: bool) -> String {
    format!(
        r#"<ToggleSwitch x:Name="{name}" IsOn="{}" OnContent="" OffContent="" MinWidth="0"/>"#,
        if on { "True" } else { "False" }
    )
}

fn toggle_row(name: &str, title: &str, description: &str, on: bool) -> String {
    row(title, description, &toggle(name, on))
}

fn combo_row(name: &str, title: &str, description: &str, items: &[&str], selected: usize) -> String {
    let options: String = items.iter().map(|i| format!(r#"<ComboBoxItem Content="{}"/>"#, esc(i))).collect();
    row(
        title,
        description,
        &format!(r#"<ComboBox x:Name="{name}" MinWidth="190" SelectedIndex="{selected}">{options}</ComboBox>"#),
    )
}

fn button_row(name: &str, title: &str, description: &str, label: &str) -> String {
    row(title, description, &format!(r#"<Button x:Name="{name}" Content="{}"/>"#, esc(label)))
}

/// Une combinaison de touches, dessinée comme une touche de clavier.
fn keycap(label: &str) -> String {
    format!(
        r#"<Border Background="{{ThemeResource ControlFillColorDefaultBrush}}" BorderBrush="{{ThemeResource ControlStrokeColorDefaultBrush}}"
        BorderThickness="1" CornerRadius="5" Padding="9,4"><TextBlock Text="{}" FontFamily="Consolas" FontSize="12"/></Border>"#,
        esc(label)
    )
}

/// Regroupe des lignes dans une seule carte, séparées par un filet.
fn group(rows: &[String]) -> String {
    let divider = r#"<Rectangle Height="1" Fill="{ThemeResource CardStrokeColorDefaultBrush}"/>"#;
    format!(
        r#"<Border Background="{{ThemeResource CardBackgroundFillColorDefaultBrush}}"
        BorderBrush="{{ThemeResource CardStrokeColorDefaultBrush}}" BorderThickness="1" CornerRadius="6">
  <StackPanel>{}</StackPanel>
</Border>"#,
        rows.join(divider)
    )
}

/// Titre d'un groupe de réglages.
fn section(title: &str) -> String {
    format!(r#"<TextBlock Text="{}" Style="{{ThemeResource BodyStrongTextBlockStyle}}" Margin="2,14,0,2"/>"#, esc(title))
}

// ------------------------------------------------------------------- Général

/// Page « Général » : thème et démarrage de l'application.
pub fn general_page(theme: usize, startup: bool, desktop_shortcut: bool) -> String {
    let body = [
        group(&[
            combo_row("gn_theme", "Thème", "Suit Windows par défaut.", &["Windows", "Clair", "Sombre"], theme),
            toggle_row("gn_startup", "Lancer avec Windows", "Démarre en arrière-plan, dans la zone de notification.", startup),
            toggle_row("gn_shortcut", "Raccourci sur le bureau", "Ajoute ou retire le raccourci de l'application sur le bureau.", desktop_shortcut),
        ]),
        format!(
            r#"<TextBlock Text="Volcanium Utilities {}" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.55" Margin="2,10,0,0"/>"#,
            env!("CARGO_PKG_VERSION")
        ),
    ]
    .concat();
    page("Général", "Réglages de l'application.", body)
}

/// Nom XAML (`x:Name`) d'un contrôle de la page IA : `ai_<rôle>_<index de l'IA>`.
pub fn ai_name(role: &str, index: usize) -> String {
    format!("ai_{role}_{index}")
}

/// Ce qu'affiche la carte d'une IA configurée.
pub struct AiCard {
    pub name: String,
    pub kind: String,
    pub extra: String,
    pub status: String,
    pub has_key: bool,
    pub placeholder: String,
}

/// Page « IA » : bouton d'ajout puis une carte par IA configurée.
pub fn ai_page(cards: &[AiCard]) -> String {
    let mut body = String::from(
        r#"<Button x:Name="ai_add" Style="{ThemeResource AccentButtonStyle}" HorizontalAlignment="Left" Margin="0,0,0,4">
  <StackPanel Orientation="Horizontal" Spacing="8"><FontIcon Glyph="&#xE710;" FontSize="14"/><TextBlock Text="Ajouter une IA"/></StackPanel>
</Button>"#,
    );
    if cards.is_empty() {
        body.push_str(&format!(
            r#"{CARD_OPEN}<TextBlock Text="Aucune IA configurée pour le moment. Ajoutez-en une pour que les utilitaires puissent s'en servir." TextWrapping="Wrap" Opacity="0.8"/></Border>"#
        ));
    }
    for (i, c) in cards.iter().enumerate() {
        body.push_str(&format!(
            r#"{CARD_OPEN}
  <StackPanel Spacing="12">
    <Grid ColumnDefinitions="*,Auto">
      <StackPanel Spacing="2">
        <TextBlock Text="{name}"/>
        <TextBlock Text="{kind}" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7"/>
        <TextBlock Text="{extra}" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7" IsTextSelectionEnabled="True"/>
      </StackPanel>
      <TextBlock x:Name="{n_status}" Grid.Column="1" Text="{status}" Opacity="{opacity}"
                 VerticalAlignment="Center" Style="{{ThemeResource CaptionTextBlockStyle}}"/>
    </Grid>
    <Grid ColumnDefinitions="*,Auto,Auto" ColumnSpacing="8">
      <PasswordBox x:Name="{n_key}" PlaceholderText="Nouvelle clé API ({placeholder})"/>
      <Button x:Name="{n_save}" Grid.Column="1" Content="Enregistrer la clé"/>
      <Button x:Name="{n_delete}" Grid.Column="2" Content="Supprimer l'IA"/>
    </Grid>
  </StackPanel>
</Border>"#,
            name = esc(&c.name),
            kind = esc(&c.kind),
            extra = esc(&c.extra),
            status = esc(&c.status),
            placeholder = esc(&c.placeholder),
            opacity = if c.has_key { "1" } else { "0.6" },
            n_status = ai_name("status", i),
            n_key = ai_name("key", i),
            n_save = ai_name("save", i),
            n_delete = ai_name("delete", i),
        ));
    }
    page(
        "Mes IA",
        "Les IA utilisables par les utilitaires. Les clés sont stockées dans le Gestionnaire d'identifiants de Windows.",
        body,
    )
}

/// Modale « Ajouter une IA ». Les boutons d'action sont dans le contenu (le
/// bouton « Annuler » est celui de la modale).
pub fn add_dialog() -> String {
    let items: String = crate::ai::KINDS
        .iter()
        .map(|k| format!(r#"<ComboBoxItem Content="{}"/>"#, esc(k.name)))
        .collect();
    format!(
        r#"<ContentDialog {NS} Title="Ajouter une IA">
  <!-- Taille fixe dès l'ouverture : le champ URL et le message d'erreur apparaissent
       sans jamais agrandir la modale. -->
  <Grid RowDefinitions="*,Auto" MinWidth="520" MinHeight="470">
   <StackPanel Spacing="14">
    <ComboBox x:Name="dlg_kind" Header="Type d'IA" HorizontalAlignment="Stretch" SelectedIndex="0">{items}</ComboBox>
    <TextBox x:Name="dlg_name" Header="Nom (facultatif)"/>
    <TextBox x:Name="dlg_url" Header="URL de l'API" PlaceholderText="https://exemple.fr/v1" Visibility="Collapsed"/>
    <TextBox x:Name="dlg_model" Header="Modèle (facultatif)"/>
    <PasswordBox x:Name="dlg_key" Header="Clé API"/>
    <TextBlock x:Name="dlg_error" Visibility="Collapsed" TextWrapping="Wrap"
               Foreground="{{ThemeResource SystemFillColorCriticalBrush}}"/>
   </StackPanel>
    <StackPanel Grid.Row="1" Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right" VerticalAlignment="Bottom">
      <Button x:Name="dlg_cancel" Content="Annuler" MinWidth="96"/>
      <Button x:Name="dlg_add" Content="Ajouter" MinWidth="96" Style="{{ThemeResource AccentButtonStyle}}"/>
    </StackPanel>
  </Grid>
</ContentDialog>"#
    )
}

/// Page « Journal IA » : les derniers événements, du plus récent au plus ancien.
pub fn log_page(entries: &[crate::ailog::LogEntry]) -> String {
    let mut rows = String::new();
    for e in entries {
        let color = match e.level.as_str() {
            "error" => r#"Foreground="{ThemeResource SystemFillColorCriticalBrush}""#,
            "warn" => r#"Foreground="{ThemeResource SystemFillColorCautionBrush}""#,
            _ => "",
        };
        let what = if e.detail.is_empty() { e.event.clone() } else { format!("{} : {}", e.event, e.detail) };
        rows.push_str(&format!(
            // Colonne de l'heure à largeur automatique, texte qui prend le reste et passe à la ligne :
            // la ligne s'adapte à n'importe quelle largeur.
            r#"<Grid ColumnDefinitions="Auto,*" ColumnSpacing="14">
  <TextBlock Text="{time}" FontFamily="Consolas" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7"/>
  <StackPanel Grid.Column="1" Spacing="1">
    <TextBlock Text="{ai}" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7" TextTrimming="CharacterEllipsis"/>
    <TextBlock Text="{what}" TextWrapping="Wrap" Style="{{ThemeResource CaptionTextBlockStyle}}" {color}/>
  </StackPanel>
</Grid>"#,
            time = esc(&e.time),
            ai = esc(&e.ai),
            what = esc(&what),
        ));
    }
    if rows.is_empty() {
        rows = r#"<TextBlock Text="Aucun événement pour le moment." Opacity="0.7"/>"#.to_string();
    }
    let body = format!(
        r#"<StackPanel Orientation="Horizontal" Spacing="8">
  <Button x:Name="log_refresh" Content="Actualiser"/>
  <Button x:Name="log_clear" Content="Effacer le journal"/>
  <Button x:Name="log_open" Content="Ouvrir le dossier"/>
</StackPanel>
{CARD_OPEN}<StackPanel Spacing="8">{rows}</StackPanel></Border>"#
    );
    page(
        "Journal",
        "Gestion des IA et appels des utilitaires. Ni les clés ni les textes envoyés ne sont consignés.",
        body,
    )
}

/// Ce qu'affiche la page d'un outil de texte (correcteur, reformulateur).
pub struct ToolView {
    pub title: String,
    /// Titre de la liste d'options (« Ton », « Longueur »).
    pub option_title: String,
    pub subtitle: String,
    pub enable_title: String,
    pub enabled: bool,
    /// Nom de l'IA choisie, `None` si aucune.
    pub ai_name: Option<String>,
    pub hotkey: String,
    pub animate: bool,
    /// Avertissement à montrer (raccourci non enregistré par Windows, IA supprimée...).
    pub warning: Option<String>,
    /// Tons proposés (vide : pas de choix de ton) et ton sélectionné.
    pub tones: Vec<String>,
    pub tone: usize,
}

/// Page d'un outil de texte : cinq réglages dans une seule carte.
pub fn tool_page(v: &ToolView) -> String {
    let warning = v.warning.as_ref().map_or(String::new(), |w| {
        format!(
            r#"<InfoBar IsOpen="True" IsClosable="False" Severity="Warning" Message="{}" Margin="0,0,0,6"/>"#,
            esc(w)
        )
    });
    let mut rows = vec![
        toggle_row("cor_toggle", &v.enable_title, "", v.enabled),
        button_row("cor_ai", "IA", v.ai_name.as_deref().unwrap_or("Aucune IA choisie"), "Changer"),
    ];
    if !v.tones.is_empty() {
        let tones: Vec<&str> = v.tones.iter().map(String::as_str).collect();
        rows.push(combo_row("cor_tone", &v.option_title, "", &tones, v.tone));
    }
    rows.push(row(
        "Raccourci",
        "",
        &format!(
            r#"<StackPanel Orientation="Horizontal" Spacing="10">{}<Button x:Name="cor_hotkey" Content="Modifier"/></StackPanel>"#,
            keycap(&v.hotkey)
        ),
    ));
    rows.push(toggle_row(
        "cor_animate",
        "Réécriture animée",
        "Écrit le nouveau texte progressivement. Désactivez pour un collage instantané.",
        v.animate,
    ));
    page(&v.title, &v.subtitle, format!("{warning}{}", group(&rows)))
}

/// Modale « Quelle IA utiliser ? » : uniquement les IA déjà enregistrées.
pub fn ai_choice_dialog(names: &[String], selected: usize) -> String {
    let (content, buttons) = if names.is_empty() {
        (
            r#"<TextBlock TextWrapping="Wrap" Text="Aucune IA n'est enregistrée pour le moment. Ajoutez-en une dans l'onglet IA, puis activez le correcteur."/>"#.to_string(),
            r#"<Button x:Name="ch_cancel" Content="Fermer" MinWidth="96"/>"#.to_string(),
        )
    } else {
        let items: String = names.iter().map(|n| format!(r#"<ComboBoxItem Content="{}"/>"#, esc(n))).collect();
        (
            format!(
                r#"<TextBlock TextWrapping="Wrap" Text="Le texte sélectionné sera envoyé à l'IA choisie pour être corrigé."/>
    <ComboBox x:Name="ch_ai" Header="IA à utiliser" HorizontalAlignment="Stretch" SelectedIndex="{selected}">{items}</ComboBox>"#
            ),
            r#"<Button x:Name="ch_cancel" Content="Annuler" MinWidth="96"/>
      <Button x:Name="ch_ok" Content="Utiliser cette IA" MinWidth="96" Style="{ThemeResource AccentButtonStyle}"/>"#
                .to_string(),
        )
    };
    format!(
        r#"<ContentDialog {NS} Title="Quelle IA utiliser ?">
  <Grid RowDefinitions="*,Auto" MinWidth="480" MinHeight="230">
    <StackPanel Spacing="14">{content}</StackPanel>
    <StackPanel Grid.Row="1" Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right" VerticalAlignment="Bottom">
      {buttons}
    </StackPanel>
  </Grid>
</ContentDialog>"#
    )
}

/// Modale de définition du raccourci : le champ en lecture seule capte la combinaison.
pub fn hotkey_dialog(title: &str, current: &str) -> String {
    format!(
        r#"<ContentDialog {NS} Title="{title}">
  <Grid RowDefinitions="*,Auto" MinWidth="480" MinHeight="230">
    <StackPanel Spacing="14">
      <TextBlock TextWrapping="Wrap" Text="Appuyez sur la combinaison de touches souhaitée (avec au moins Ctrl, Alt, Maj ou Windows)."/>
      <TextBox x:Name="hk_box" IsReadOnly="True" Text="{current}" FontFamily="Consolas" FontSize="18" HorizontalContentAlignment="Center"/>
      <TextBlock x:Name="hk_error" Visibility="Collapsed" TextWrapping="Wrap"
                 Foreground="{{ThemeResource SystemFillColorCriticalBrush}}"/>
    </StackPanel>
    <StackPanel Grid.Row="1" Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right" VerticalAlignment="Bottom">
      <Button x:Name="hk_cancel" Content="Annuler" MinWidth="96"/>
      <Button x:Name="hk_ok" Content="Enregistrer" MinWidth="96" Style="{{ThemeResource AccentButtonStyle}}"/>
    </StackPanel>
  </Grid>
</ContentDialog>"#,
        current = esc(current),
        title = esc(title),
    )
}

/// Page « Widgets » : réglages de l'horloge du bureau, en trois groupes.
/// `bin_hidden` vaut `None` quand l'option de la corbeille n'est pas proposée (paquet MSIX).
pub fn widgets_page(s: &crate::clock_widget::Settings, bin_hidden: Option<bool>) -> String {
    let icons = match bin_hidden {
        Some(hidden) => [
            section("Icônes"),
            group(&[toggle_row("wd_bin", "Masquer la corbeille", "Retire l'icône de la corbeille du bureau.", hidden)]),
        ]
        .concat(),
        None => String::new(),
    };
    let body = [
        icons,
        section("Horloge"),
        group(&[toggle_row("wd_enabled", "Afficher l'horloge", "Heure et date sur le bureau.", s.enabled)]),
        section("Contenu de l'horloge"),
        group(&[
            toggle_row("wd_24h", "Format 24 heures", "", s.hour24),
            toggle_row("wd_seconds", "Secondes", "", s.seconds),
            toggle_row("wd_date", "Date", "", s.show_date),
            combo_row("wd_datefmt", "Format de la date", "", &["Longue", "Courte", "Numérique"], s.date_format as usize),
        ]),
        section("Apparence de l'horloge"),
        group(&[
            combo_row("wd_size", "Taille", "", &["Petite", "Moyenne", "Grande"], s.size as usize),
            combo_row("wd_style", "Style", "", &["Mica automatique", "Mica sombre", "Mica clair", "Sans fond"], s.style as usize),
        ]),
        section("Position de l'horloge"),
        group(&[
            toggle_row("wd_lock", "Verrouiller", "Le widget ne bouge plus et laisse passer les clics.", s.locked),
            toggle_row("wd_top", "Au premier plan", "Sinon il reste sur le bureau, sous les fenêtres.", s.on_top),
            button_row("wd_reset", "Position", "Glissez le widget pour le déplacer.", "Réinitialiser"),
        ]),
    ]
    .concat();
    page("Bureau", "Icônes et widgets du bureau.", body)
}

/// Question posée une seule fois, au premier lancement.
pub fn shortcut_dialog() -> String {
    format!(
        r#"<ContentDialog {NS} Title="Raccourci sur le bureau">
  <Grid RowDefinitions="*,Auto" MinWidth="440" MinHeight="190">
    <StackPanel Spacing="10">
      <TextBlock TextWrapping="Wrap" Text="Voulez-vous créer un raccourci de Volcanium Utilities sur le bureau ?"/>
      <TextBlock TextWrapping="Wrap" Style="{{ThemeResource CaptionTextBlockStyle}}" Opacity="0.7"
                 Text="L'application est déjà dans le menu Démarrer. Vous pourrez ajouter ou retirer ce raccourci plus tard dans Général."/>
    </StackPanel>
    <StackPanel Grid.Row="1" Orientation="Horizontal" Spacing="8" HorizontalAlignment="Right" VerticalAlignment="Bottom">
      <Button x:Name="sc_no" Content="Non merci" MinWidth="96"/>
      <Button x:Name="sc_yes" Content="Créer le raccourci" MinWidth="96" Style="{{ThemeResource AccentButtonStyle}}"/>
    </StackPanel>
  </Grid>
</ContentDialog>"#
    )
}
