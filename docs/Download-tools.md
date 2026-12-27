# Téléchargements en lecture seule

Avec la permission `downloads`, appeler `vision_downloads` sans paramètre. Les files ARR (`queues`) et les tâches natives (`clients`) peuvent décrire le même transfert. Ne pas additionner leurs compteurs.

Chaque client fournit au plus 25 exemples, son état de disponibilité et son nombre de tâches observées. `observed: null` indique une absence de mesure. Vérifier `truncated` avant de conclure à l’absence d’une tâche. Les vitesses sont exprimées en octets par seconde. La progression du fournisseur RDT ne prouve pas l’import local.

Pour RDT-Client, `uniqueObservedHash` indique une seule empreinte correspondante dans les tâches et files observées. Utiliser ensemble la source, le type et l’identifiant du média. Une file partielle peut masquer des doublons.
Dans ce cas, `incompleteEvidence` suspend le lien média même si une empreinte correspond. RDT fournit une liste native bornée, sans curseur de page. Au-delà des limites de taille, la lecture est indisponible.
Download Station ne fournit pas d’identifiant commun dans cet aperçu. Les titres, chemins, empreintes et destinations restent privés.

Pour Download Station, `probableTitleAndSize` indique une hypothèse dans `candidateMedia`. Le titre exact après retrait des espaces de bord et la taille entière positive en octets doivent être uniques des deux côtés, y compris au-delà des 25 exemples. Le client ARR doit porter le nom Download Station, DownloadStation ou Synology Download Station, sans distinction de casse. Un nom personnalisé peut empêcher la suggestion.

`incompleteEvidence` signale une lecture incomplète. `ambiguousOrMissingId` indique une collision ou des données insuffisantes pour attribuer le candidat. `noSharedIdentifier` ne permet aucune attribution. Ne jamais utiliser un candidat comme lien vérifié, fusionner des tâches ou déclencher une action sur cette base.

Download Station lit au maximum quatre pages de 500 tâches dans une session. Le décalage avance du nombre de tâches reçues. Une page répétée, un total incohérent, une interruption après une page valide ou une limite atteinte avant la fin donnent un état partiel. Les identifiants natifs restent internes et servent à détecter les doublons. Sans eux, la lecture ne dépasse pas la première page. Un délai global dépassé peut rendre le client indisponible.
