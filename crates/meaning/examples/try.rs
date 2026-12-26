//! cargo run --release -p dalycinema-meaning --example try -- <папка с моделью>
use dalycinema_meaning::{Meaning, Text, close};
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = std::env::args().nth(1).ok_or("папка с моделью?")?;
    let t = Instant::now();
    let m = Meaning::open(dir.as_ref())?;
    println!("открыта за {:?}", t.elapsed());
    let films = [
        (
            "Красная пустыня",
            "Экспедиция улетает без инженера, и тот учится выживать один на чужой планете: чинит связь и сажает овощи под куполом.",
        ),
        ("Дом у маяка", "Семья переезжает в старый дом на берегу, и по ночам в пустой комнате кто-то ходит."),
        ("The Long Shift", "Two detectives have one night to find a missing witness before the trial begins."),
        ("Кухня на колёсах", "Повар теряет ресторан, покупает фургон и вместе с сыном колесит по стране, продавая бутерброды."),
        ("Останній потяг", "Дівчина щовечора зустрічає на станції пасажира, якого вранці ніхто не пам'ятає."),
    ];
    let v = films.map(|(name, text)| m.vector(Text::Passage, &format!("{name}. {text}")));
    for q in [
        "парень застрял на Марсе и выращивает картошку",
        "дом с привидениями",
        "полицейские ищут свидетеля",
        "добрая комедия про еду",
        "таинственный пассажир поезда",
    ] {
        let q_v = m.vector(Text::Query, q)?;
        let mut all: Vec<_> = films.iter().zip(&v).map(|(f, v)| (close(&q_v, v.as_ref().unwrap()), f.0)).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        println!("{q}: {:?}", all);
    }
    let long = "Экспедиция улетает без инженера, и тот учится выживать один на чужой планете. ".repeat(20);
    for (name, text) in [("запрос", "дом с привидениями"), ("описание", films[0].1), ("длинное", long.as_str())]
    {
        let t = Instant::now();
        for _ in 0..10 {
            m.vector(Text::Passage, text)?;
        }
        println!("{name}: {:?}", t.elapsed() / 10);
    }
    Ok(())
}
