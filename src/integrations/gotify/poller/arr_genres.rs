//! Canonical ARR genre labels in English, French, Spanish, Italian and German.
const GENRES: &[[&str; 5]] = &[
    ["Action", "Action", "Acción", "Azione", "Action"],
    [
        "Adventure",
        "Aventure",
        "Aventura",
        "Avventura",
        "Abenteuer",
    ],
    [
        "Animation",
        "Animation",
        "Animación",
        "Animazione",
        "Animation",
    ],
    ["Anime", "Anime", "Anime", "Anime", "Anime"],
    ["Comedy", "Comédie", "Comedia", "Commedia", "Komödie"],
    ["Crime", "Policier", "Crimen", "Poliziesco", "Krimi"],
    [
        "Documentary",
        "Documentaire",
        "Documental",
        "Documentario",
        "Dokumentation",
    ],
    ["Drama", "Drame", "Drama", "Dramma", "Drama"],
    ["Family", "Familial", "Familia", "Famiglia", "Familie"],
    ["Fantasy", "Fantastique", "Fantasía", "Fantasy", "Fantasy"],
    ["History", "Histoire", "Historia", "Storia", "Geschichte"],
    ["Horror", "Horreur", "Terror", "Orrore", "Horror"],
    ["Music", "Musique", "Música", "Musica", "Musik"],
    ["Mystery", "Mystère", "Misterio", "Mistero", "Mystery"],
    ["Romance", "Romance", "Romance", "Romantico", "Romantik"],
    [
        "Science Fiction",
        "Science-fiction",
        "Ciencia ficción",
        "Fantascienza",
        "Science-Fiction",
    ],
    [
        "TV Movie",
        "Téléfilm",
        "Película de TV",
        "Film TV",
        "Fernsehfilm",
    ],
    ["Thriller", "Thriller", "Suspense", "Thriller", "Thriller"],
    ["War", "Guerre", "Guerra", "Guerra", "Krieg"],
    ["Western", "Western", "Wéstern", "Western", "Western"],
    ["Reality", "Téléréalité", "Realidad", "Reality", "Reality"],
    ["Sport", "Sport", "Deporte", "Sport", "Sport"],
    ["Children", "Jeunesse", "Infantil", "Bambini", "Kinder"],
    ["Suspense", "Suspense", "Suspenso", "Suspense", "Spannung"],
    [
        "Action & Adventure",
        "Action et aventure",
        "Acción y aventura",
        "Azione e avventura",
        "Action und Abenteuer",
    ],
    [
        "Sci-Fi & Fantasy",
        "Science-fiction et fantastique",
        "Ciencia ficción y fantasía",
        "Fantascienza e fantasy",
        "Science-Fiction und Fantasy",
    ],
    [
        "War & Politics",
        "Guerre et politique",
        "Guerra y política",
        "Guerra e politica",
        "Krieg und Politik",
    ],
];

pub(super) fn localize<'a>(name: &'a str, language: &str) -> &'a str {
    let column = match language {
        "fr" => 1,
        "es" => 2,
        "it" => 3,
        "de" => 4,
        _ => 0,
    };
    let key = match name.trim().to_ascii_lowercase().as_str() {
        "sci-fi" | "science-fiction" => "Science Fiction",
        "sports" => "Sport",
        _ => name.trim(),
    };
    GENRES
        .iter()
        .find(|row| row[0].eq_ignore_ascii_case(key))
        .map_or(name, |row| row[column])
}

#[cfg(test)]
#[test]
fn preserves_custom_genres_and_localizes_known_provider_terms() {
    assert_eq!(localize("sci-fi", "fr"), "Science-fiction");
    assert_eq!(localize("Comedy", "it"), "Commedia");
    assert_eq!(localize("Adventure", "de"), "Abenteuer");
    assert_eq!(localize("Horror", "es"), "Terror");
    assert_eq!(localize("Drama", "en"), "Drama");
    assert_eq!(localize("Custom", "fr"), "Custom");
}
