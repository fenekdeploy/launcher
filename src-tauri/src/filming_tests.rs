use super::*;
use serde_json::json;

fn good() -> Value {
    let file = |n: u64| json!({ "sha256": "ab".repeat(32), "size": n });
    json!({
        "mod": "fenek-grapple", "title": "Fenek Grapple & Glider", "game": "26.4.1",
        "loader": "fabric", "scenes": 12,
        "places": [{ "id": "badlands-1", "land": "badlands", "world": file(40_000), "picture": file(30_000) }],
    })
}

fn list(one: Value) -> Value {
    json!({ "about": "x", "mods": [one] })
}

fn with(path: &str, value: Value) -> Value {
    let mut one = good();
    *one.pointer_mut(path).unwrap() = value;
    list(one)
}

#[cfg(dev_tree)]
const LIST: &str = include_str!("../../shared/filming.json");

#[cfg(dev_tree)]
#[test]
fn our_list_is_read_and_every_land_has_a_name() {
    let mods = read(&serde_json::from_str(LIST).unwrap()).expect("our list");
    assert!(!mods.is_empty());
    for film in &mods {
        for place in &film.places {
            assert!(LANDS.contains(&place.land.as_str()), "{}", place.land);
            SourcePolicy::Filming.check(&place.world_url()).unwrap();
            SourcePolicy::Filming.check(&place.picture_url()).unwrap();
        }
    }
    let words: Value =
        serde_json::from_str(include_str!("../../src/locales/messages/en.json")).unwrap();
    let text = words.to_string();
    for land in LANDS {
        assert!(text.contains(&format!("\"{land}\":")), "{land}");
    }
}

#[test]
fn junk_in_the_list_is_refused_whole() {
    assert!(read(&list(good())).is_some());
    let place = good()["places"][0].clone();
    for bad in [
        json!({}),
        json!({ "mods": {} }),
        json!({ "mods": [], "more": 1 }),
        json!({ "mods": [good(), good()] }),
        with("/mod", json!("../x")),
        with("/title", json!("a\nb")),
        with("/title", json!("")),
        with("/game", json!("26.4/../x")),
        with("/loader", json!("forge")),
        with("/scenes", json!(0)),
        with("/scenes", json!(25)),
        with("/places", json!([])),
        with("/places", json!([place.clone(), place.clone()])),
        with("/places/0/id", json!("a/b")),
        with("/places/0/id", json!("-a")),
        with("/places/0/land", json!("<b>")),
        with("/places/0/world/sha256", json!("AB".repeat(32))),
        with("/places/0/world/size", json!(MAX_WORLD + 1)),
        with("/places/0/picture/size", json!(0)),
        with("/places/0/picture", json!("https://example.org/x.webp")),
    ] {
        assert!(read(&bad).is_none(), "{bad}");
    }
}

#[test]
fn a_places_files_are_the_sites_by_their_sum() {
    let film = read(&list(good())).unwrap().remove(0);
    assert_eq!(
        film.places[0].world_url(),
        "https://fenek.to/assets/film-badlands-1-abababababab.zip"
    );
    for other in [
        "https://fenek.to/assets/site.css",
        "https://fenek.to/film-x.zip",
        "http://fenek.to/assets/film-x.zip",
        "https://fenek.to/assets/film-x.zip?y=1",
        "https://fenek.to/assets/film-x/../site.css",
        "https://example.org/assets/film-x.zip",
    ] {
        assert!(SourcePolicy::Filming.check(other).is_err(), "{other}");
    }
}

/// Each save the site serves becomes a world of the installation with the name it is given.
#[cfg(dev_tree)]
#[test]
fn every_place_unpacks_into_a_named_world() {
    let files =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../site/static/filming-worlds");
    for place in read(&serde_json::from_str(LIST).unwrap())
        .unwrap()
        .iter()
        .flat_map(|film| &film.places)
    {
        let game = tempfile::tempdir().unwrap();
        let saves = game.path().join("saves");
        let folder = crate::mods::world::unpack(
            &files.join(format!("{}.zip", place.id)),
            &saves,
            "Cherry hill",
            &crate::download::CancelToken::new(),
        )
        .unwrap();
        crate::worlds::saves::rename(&saves.join(&folder), "Cherry hill").unwrap();
        let (worlds, total) = crate::worlds::saves::list(game.path());
        assert_eq!((worlds.len(), total), (1, 1), "{}", place.id);
        assert_eq!(worlds[0].name, "Cherry hill");
        for kept in [
            "datapacks/film/pack.mcmeta",
            "resourcepacks/resources.zip",
            "data/minecraft/world_gen_settings.dat",
        ] {
            assert!(
                saves.join(&folder).join(kept).is_file(),
                "{} {kept}",
                place.id
            );
        }
    }
}
