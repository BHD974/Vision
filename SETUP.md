# ArrManager / Vision — installation locale

Vision propose une interface authentifiée, les intégrations Radarr, Sonarr, Prowlarr et Plex (lecture seule pour Plex). Les téléchargements restent manuels et explicitement confirmés.

Depuis la racine du dépôt, définir `ARR_MANAGER_ACCESS_TOKEN` dans un fichier `.env` local non versionné, avec une valeur secrète unique d’au moins 32 caractères. Conserver cette valeur et sauvegarder `./config` de manière sécurisée.

```bash
docker compose up -d --build
curl http://127.0.0.1:8080/health
```

Ouvrir `http://127.0.0.1:8080/` depuis l'hôte, puis configurer le compte et les services dans Vision. Le port est lié à la boucle locale. Pour un accès distant, utiliser un proxy inverse sécurisé. Ne jamais exposer les secrets ni monter les médias ou le NAS.
