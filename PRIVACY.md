# Politique de confidentialité de Volcanium Utilities

*Dernière mise à jour : 10 décembre 2026*

Cette politique explique quelles données l'application Volcanium Utilities (« l'application ») manipule, où elles vont et comment les supprimer. Elle s'applique à toutes les versions de l'application, qu'elle soit installée depuis le Microsoft Store ou depuis GitHub.

## En bref

* **Volcanium Studio ne collecte aucune donnée.** L'application n'a ni compte, ni télémétrie, ni statistiques d'usage, ni publicité, et elle ne contacte aucun serveur de Volcanium Studio.
* **Le texte que vous sélectionnez n'est envoyé qu'au fournisseur d'IA que vous avez choisi**, et seulement quand vous utilisez un raccourci d'un outil de texte.
* **Vos clés API restent sur votre ordinateur**, dans le Gestionnaire d'identifiants de Windows.
* **Tout le reste (réglages, journal) reste sur votre ordinateur.**

## 1. Données envoyées à un fournisseur d'IA

Les outils de texte (correcteur, reformulateur, résumeur) ont besoin d'une IA. C'est vous qui ajoutez une ou plusieurs IA dans l'onglet « Mes IA », avec vos propres clés.

Quand vous utilisez le raccourci d'un outil, l'application envoie **directement** au fournisseur choisi pour cet outil, en connexion chiffrée (HTTPS) :

* le texte sélectionné ;
* les consignes de l'outil (par exemple « corrige ce texte » ou le ton demandé) ;
* votre clé API pour ce fournisseur, qui sert à vous identifier auprès de lui.

Rien n'est envoyé tant que vous n'utilisez pas un raccourci. Le texte ne passe par aucun intermédiaire et n'est jamais envoyé à Volcanium Studio.

Les fournisseurs pris en charge sont :

| Fournisseur | Service contacté |
|---|---|
| Google (Gemini) | `generativelanguage.googleapis.com` |
| Anthropic (Claude) | `api.anthropic.com` |
| Mistral AI | `api.mistral.ai` |
| xAI (Grok) | `api.x.ai` |
| OpenAI (ChatGPT) | `api.openai.com` |
| Service compatible avec l'API de ChatGPT | l'adresse que vous indiquez (par exemple un serveur sur votre propre ordinateur) |

**Ce que le fournisseur fait du texte relève de sa propre politique de confidentialité et de vos conditions d'utilisation chez lui**, pas de celle-ci : conservation, utilisation pour entraîner ses modèles, pays de traitement, etc. Consultez-les avant d'envoyer des textes confidentiels. Avec un serveur local, le texte ne quitte pas votre ordinateur.

## 2. Données conservées sur votre ordinateur

| Donnée | Emplacement | Contenu |
|---|---|---|
| Clés API | Gestionnaire d'identifiants de Windows (entrées `Volcanium.Utilities/ai/…`) | Chiffrées par Windows pour votre session. Jamais écrites dans un fichier de l'application ni dans le journal. |
| Liste des IA | dossier de données de l'application, `ai.json` | Nom, type, adresse de l'API et modèle de chaque IA, sans clé. |
| Réglages | dossier de données de l'application, fichiers `.json` | Raccourcis, ton, options d'affichage, position du widget horloge, etc. |
| Journal des IA | dossier de données de l'application, `logs\ai.jsonl` (1 Mo au plus, plus une archive) | Date, IA et outil utilisés, durée, réussite ou message d'erreur, type de champ où se trouvait la sélection (par exemple « zone de texte modifiable »), ajouts et suppressions d'IA, changements de raccourci. **Ni les clés, ni le texte sélectionné, ni la réponse, ni le nom des fenêtres.** Consultable et effaçable dans l'application. |

Le dossier de données de l'application est `%APPDATA%\Volcanium\Utilities`. Avec la version du Microsoft Store, Windows peut le placer dans le dossier propre au paquet de l'application.

Aucune de ces données n'est transmise à Volcanium Studio ni à un tiers.

## 3. Presse-papiers, clavier et paramètres de Windows

* **Presse-papiers et clavier.** Pour lire la sélection et la remplacer par le résultat, l'application simule Ctrl+C et Ctrl+V ou des frappes de clavier, puis remet dans le presse-papiers ce qu'il contenait avant. Elle n'enregistre pas ce que vous tapez : elle ne réagit qu'à ses propres raccourcis.
* **Paramètres de Windows.** Les options « Démarrer avec Windows » et « Masquer la corbeille » modifient les réglages correspondants de votre session Windows, uniquement si vous les activez.

## 4. Microsoft Store

Si vous installez l'application depuis le Microsoft Store, Microsoft traite des données liées à l'achat, à l'installation et aux mises à jour, selon sa propre [déclaration de confidentialité](https://privacy.microsoft.com/fr-fr/privacystatement). Volcanium Studio peut recevoir de Microsoft des statistiques agrégées et anonymes (nombre d'installations, rapports de plantage fournis par Windows), sans accès à votre identité.

## 5. Supprimer vos données

* **Clés API :** supprimez l'IA dans l'onglet « Mes IA », ou effacez les entrées `Volcanium.Utilities/ai/…` dans le Gestionnaire d'identifiants de Windows.
* **Journal :** utilisez le bouton d'effacement du journal dans l'application.
* **Tout le reste :** désinstallez l'application, puis supprimez le dossier `%APPDATA%\Volcanium\Utilities` s'il existe encore.
* **Textes déjà envoyés à un fournisseur d'IA :** adressez-vous à ce fournisseur.

Comme Volcanium Studio ne détient aucune donnée vous concernant, il n'y a rien à lui demander de consulter, de corriger ou de supprimer. Vos droits au titre du RGPD s'exercent auprès du fournisseur d'IA que vous utilisez.

## 6. Enfants

L'application ne s'adresse pas spécifiquement aux enfants et ne collecte aucune donnée, y compris les leurs.

## 7. Modifications

Si le fonctionnement de l'application change d'une manière qui touche à vos données, cette politique sera mise à jour, avec une nouvelle date en haut de page. Son historique est visible dans le dépôt GitHub du projet.

## 8. Contact

Pour toute question sur cette politique, ouvrez une issue sur le dépôt [github.com/volcanium/volcanium-utilities](https://github.com/volcanium/volcanium-utilities/issues). Pour signaler une faille de sécurité, suivez [SECURITY.md](SECURITY.md).
