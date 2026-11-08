# Contribuer à Volcanium Utilities

Merci de votre intérêt. Voici comment aider.

## Signaler un problème

Ouvrez une [issue](https://github.com/volcanium/volcanium-utilities/issues) en indiquant :

* votre version de Windows (par exemple 11 24H2) et la version de l'application ;
* ce que vous avez fait, ce que vous attendiez et ce qui s'est passé ;
* pour un outil de texte, l'application où vous sélectionniez le texte, et les lignes pertinentes du **Journal** de l'application. Il ne contient ni clés ni textes envoyés, mais relisez-le avant de le partager.

Ne publiez jamais une clé API, même partielle.

## Proposer une modification

1. Ouvrez d'abord une issue pour discuter d'un changement important.
2. Créez une branche, puis une *pull request* décrivant le but et ce qui a été vérifié.
3. Vérifiez que le projet compile : `cargo check` et `cargo build --release`.
4. Gardez les changements ciblés : une idée par *pull request*.

Style du code :

* commentaires et textes de l'interface en français, avec des phrases complètes ;
* pas de `unwrap()` ni de `expect()` sur une entrée de l'utilisateur ou un résultat du système ;
* le code `unsafe` reste au plus près de l'appel système qui l'exige.

## Licence des contributions

Le projet est sous licence [PolyForm Noncommercial 1.0.0](LICENSE). En envoyant une contribution, vous acceptez :

* qu'elle soit distribuée sous cette même licence ;
* que Volcanium Studio puisse la redistribuer, y compris sous d'autres conditions, par exemple une licence commerciale séparée ;
* que vous en avez le droit (c'est votre œuvre, ou vous êtes autorisé à la partager).

Si cela ne vous convient pas, dites-le avant de contribuer.
