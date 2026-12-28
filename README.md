# Volcanium Utilities

Utilitaires pour Windows 11, avec les contrôles natifs de WinUI 3 (comme Paramètres et PowerToys), écrits en Rust et aux couleurs de Volcanium.

> **Source disponible, usage non commercial.** Le code est public et vous pouvez l'utiliser, l'étudier et le modifier librement, mais pas le vendre ni l'utiliser dans un cadre commercial. Voir [Licence](#licence).

## Ce que fait l'application

**Outils de texte par IA.** Sélectionnez du texte dans n'importe quelle application, utilisez le raccourci : une bulle animée apparaît au-dessus du texte pendant que l'IA travaille.

| Outil | Raccourci par défaut | Résultat |
|---|---|---|
| Correcteur | Ctrl + Alt + K | Le texte est remplacé par sa version corrigée |
| Reformulateur | Ctrl + Alt + R | Le texte est reformulé dans le ton choisi (ou demandé à chaque fois) |
| Résumeur | Ctrl + Alt + S | Le texte est remplacé dans un champ de saisie, sinon le résumé s'affiche dans la bulle |

Chaque outil a son raccourci modifiable, son IA, et une réécriture animée que l'on peut désactiver.

**IA prises en charge.** Gemini, Claude, Mistral, Grok, ChatGPT, et tout service compatible avec l'API de ChatGPT (serveur local compris). Vous ajoutez vos IA, avec vos propres clés, dans l'onglet « Mes IA ». Un journal des appels est consultable, sans les clés ni les textes envoyés.

**Bureau.** Une horloge sur le bureau (heure et date, animations à chaque changement, fond verre dépoli, déplaçable, verrouillable, très économe en ressources) et une option pour masquer la corbeille.

**Application.** Elle reste dans la zone de notification quand on ferme la fenêtre, peut démarrer avec Windows, et suit le thème clair ou sombre.

## Confidentialité

* Aucune télémétrie, aucun serveur Volcanium : l'application ne contacte que le fournisseur d'IA que vous avez choisi.
* Le texte sélectionné est envoyé à ce fournisseur **uniquement** quand vous utilisez un raccourci. Consultez sa politique de confidentialité.
* Les clés API sont stockées dans le Gestionnaire d'identifiants de Windows, chiffrées pour votre session. Elles ne sont jamais écrites dans un fichier de l'application ni dans le journal.
* Pour copier et remplacer le texte, l'application simule Ctrl+C et Ctrl+V ou des frappes de clavier, puis restaure le texte du presse-papiers.

Politique de confidentialité complète : [PRIVACY.md](PRIVACY.md).

## Prérequis

* Windows 11.
* Le runtime Windows App SDK 2, installé automatiquement avec le paquet MSIX.
* Pour compiler : [Rust](https://rustup.rs) (chaîne stable, cible `x86_64-pc-windows-msvc`) et les outils de build C++ de Visual Studio.

## Compiler et lancer

```bash
cargo run
```

Fermez l'application avant de recompiler : Windows verrouille l'exécutable en cours d'exécution.

## Construire le paquet MSIX

Le script `packaging/build-msix.ps1` compile en mode release, génère les images depuis l'icône vectorielle, le manifeste et le paquet. Il demande le SDK Windows 10 ou 11 (outils `makeappx` et `makepri`).

```bash
powershell -ExecutionPolicy Bypass -File packaging\build-msix.ps1
```

Pour essayer le paquet sur votre poste, ajoutez `-Sign` : un certificat de test est créé et le script affiche la commande pour l'approuver. Pour une publication, passez l'identité fournie par le Centre partenaires avec `-Publisher`, `-IdentityName` et `-PublisherDisplayName`.

## Organisation du code

| Fichier | Rôle |
|---|---|
| `src/main.rs` | Démarrage, fenêtre WinUI 3, navigation |
| `src/xaml.rs` | Interface en XAML chargé à l'exécution |
| `src/corrector.rs` | Outils de texte : correcteur, reformulateur, résumeur |
| `src/overlay.rs` | Bulle animée (Direct2D), choix du ton, résultat |
| `src/clock_widget.rs` | Widget horloge du bureau |
| `src/llm.rs`, `src/ai.rs`, `src/secrets.rs` | Appels aux IA, liste des IA, clés |
| `src/hotkey.rs`, `src/anchor.rs` | Raccourcis globaux, position et type de la sélection |
| `src/frost.rs`, `src/appicon.rs` | Fond flou, icône vectorielle |
| `packaging/` | Manifeste et script du paquet MSIX |

Les liaisons WinUI 3 viennent de la crate [`naui-winui3`](https://crates.io/crates/naui-winui3).

## Licence

Ce projet est distribué sous la licence **[PolyForm Noncommercial 1.0.0](LICENSE)**.

* Vous pouvez l'utiliser, le copier, le modifier et le redistribuer pour tout usage **non commercial** : personnel, étude, recherche, associations, établissements d'enseignement, organismes publics.
* Vous ne pouvez **pas** le vendre, le redistribuer contre paiement, l'inclure dans un produit ou un service commercial, ni l'utiliser pour le compte d'une entreprise à but lucratif.
* Toute redistribution doit conserver le texte de la licence et le fichier [NOTICE](NOTICE).

Cette licence rend le code **disponible**, mais n'est pas une licence « open source » au sens de l'Open Source Initiative, car celle-ci n'admet pas de restriction d'usage commercial. Pour un usage commercial, contactez Volcanium Studio (via une issue ou le profil GitHub du dépôt) afin d'obtenir une licence séparée.

Le nom Volcanium, le logo et l'icône restent la propriété de Volcanium Studio.

## Contribuer

Les signalements et les propositions sont les bienvenus : voir [CONTRIBUTING.md](CONTRIBUTING.md). Pour une faille de sécurité, voir [SECURITY.md](SECURITY.md).
