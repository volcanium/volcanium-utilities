# Sécurité

## Signaler une vulnérabilité

Ne publiez pas de faille dans une issue publique. Utilisez le signalement privé de GitHub :
onglet **Security** du dépôt, puis **Report a vulnerability**.

Indiquez la version concernée, les étapes pour reproduire le problème et son impact. Vous recevrez
une réponse dès que possible, et le correctif sera publié avant toute divulgation détaillée.

## Ce qui compte comme faille

* fuite ou stockage non protégé d'une clé API ;
* envoi de texte à un destinataire autre que le fournisseur d'IA choisi ;
* exécution de code ou modification de texte dans une fenêtre que l'utilisateur n'a pas ciblée ;
* contournement du contrôle qui empêche de modifier du texte hors d'un champ de saisie.

## Rappels

* Les clés API sont stockées dans le Gestionnaire d'identifiants de Windows, jamais dans un fichier.
* L'application n'envoie rien tant qu'aucun raccourci n'est utilisé, et ne contacte que le fournisseur
  d'IA choisi par l'utilisateur.
