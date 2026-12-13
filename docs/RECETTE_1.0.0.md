# Recette de préparation — Vision 1.0.0 Stable

**État : RC1 validée ; stable 1.0.0 publiée ultérieurement (historique).**

Recette globale validée ; la pochette d'album récente est apparue après actualisation Plex. La promotion Stable ne modifie aucune fonctionnalité. Vérifier version, démarrage, configuration et affichage après installation.

## Vérifications d'installation
- Version de build explicitement identifiée ; conservation des réglages et intégrations.
- Docker/CI verts sur le SHA exact ; image GHCR vérifiée après autorisation.
- Sauvegarde compatible de la configuration et digest de retour arrière connus ; mise à jour Portainer manuelle uniquement.

## Affichage média
- Dashboard : affiches Sonarr et Radarr inchangées.
- Monitoring : pochettes Plex et fallback Deezer restent opérationnels.
- Historique (archive locale) : pochettes Plex sur lectures récentes **et anciennes**, y compris titres dont les métadonnées manquaient avant cette correction.
- Historique Plex (intégration) : pochettes natives ou fallback Deezer sur identité artiste+album exacte.
- Exemple de piste à examiner : Eminem / Lose Yourself ; ne jamais déduire un album depuis le seul titre de piste.
- Livres audio : afficher la couverture native si Plex la fournit, sans réutiliser une pochette Deezer incorrecte ; vérifier la séparation des statistiques musicales.
- Classements, filtres, pagination historique, F5 et images supprimées lors d'un rafraîchissement corrects.

## Console
- Après visite de Monitoring puis des deux Historiques : `artwork`, F5, `artwork`, `report`.
- Relever les compteurs d'erreurs natives, déclenchements de fallback, chargements de fallback et raisons de non-correspondance Deezer.
- La réussite d'une requête ou un compteur positif ne prouve pas à elle seule une pochette visible. Vérification visuelle indispensable.
- Revoir Seerr : `WARN` du compte distinct des contrôles de disponibilité volontairement `SKIP` sans titre réel ; aucune demande envoyée.

## Seerr — contrôle de compatibilité
- Vérifier le motif du diagnostic de compte, sans soumettre de demande.
- Si une disponibilité ne peut pas être établie, conserver le refus ; ne pas contourner les limites de pagination.
- Les tests simulés couvrent les réponses incomplètes ; la compatibilité avec le serveur réel reste à vérifier.

## Non-régression et sécurité
- Douze intégrations et tests non visuels ; Quven REST/MCP, Gateway, approbation humaine, Gotify et Discovery.
- Storage Optimizer, Media Doctor, Predictive Intelligence, Vision Context Engine, Theme Studio et visibilité des modules.
- Aucun accès NAS, téléchargement ou suppression de média ; aucune exécution MCP ni soumission Seerr.
- Conserver la possibilité de retour manuel au digest RC1 indiqué dans PROJECT_STATUS.md si régression bloquante.

**Fusion et publication Stable uniquement après CI verte et autorisation explicite.**
