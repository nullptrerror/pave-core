// Copyright 2026 Matias Miranda Noriega (NullPtrError)
// SPDX-License-Identifier: MPL-2.0

//! The small words that each text of a language has many of, such as "the", "of" and "and". They say
//! which language a text is in, whatever it is about.

use crate::fasthash::FastMap;
use std::sync::OnceLock;

/// The code, the name and the most frequent small words of a language in Latin letters. Words that
/// end in an apostrophe stand before another word, as in "l'eau".
const LANGUAGES: &[(&str, &str, &str)] = &[
    (
        "ca",
        "Catalan",
        "el la els les de del dels un una i en a que és per amb no es al als com més o però aquest \
         aquesta són ha ser entre quan molt sense sobre també fins hi on des tot seu seva seus pel \
         va han cada l' d' s' n'",
    ),
    (
        "cs",
        "Czech",
        "a v se na je že s z do o to i jako pro za by k po od ve si ale ze jsou tak podle které \
         který která při nebo být však bude jeho byl bylo byla ke jen není co už pod až také mezi \
         aby jsem kde před proto",
    ),
    (
        "da",
        "Danish",
        "og at det i en som på er af for med den til et om har ikke de fra så kan ved eller var men \
         skal sig sin hvor efter over også under vi han hun da når nu dem denne dette mellem havde \
         bliver blev alle andre meget være deres",
    ),
    (
        "de",
        "German",
        "der die das und in den von zu mit sich des auf für ist im dem nicht ein eine als auch es \
         an werden aus er hat dass sie nach wird bei einer um am sind noch wie einem über einen so \
         zum haben nur oder aber vor zur bis mehr durch sein wurde wenn ihr ihre kann können sowie \
         diese dieser wir ich unter gegen vom",
    ),
    (
        "en",
        "English",
        "the of and to in is that for with as was on are by this be at from or an a which not have \
         it you will can his her they has been were their would there all more if no when who what \
         its we our do your may should must he she than these those into also such any other about",
    ),
    (
        "es",
        "Spanish",
        "el la los las de del un una y en a que es por con para se no su sus al lo como más o pero \
         este esta son ha fue ser entre cuando muy sin sobre también hasta hay donde quien desde \
         todo nos durante todos uno les ni contra otros ese eso si ya está han esto estos estas",
    ),
    (
        "fi",
        "Finnish",
        "ja on ei se että oli ovat kun niin mutta myös hän tai jos joka sekä mukaan ole vain voi \
         sen kuin jotka tämä tässä jo olla mitä ne olisi jonka sitä hänen he minä sinä me te siitä \
         noin ennen jälkeen kanssa voidaan",
    ),
    (
        "fr",
        "French",
        "le la les de des du un une et en à est que qui dans pour sur pas par ce il au aux plus ne \
         se sont avec son sa ses ou cette ces mais comme nous vous leur été être elle ont si tout \
         dont sans ainsi peut y l' d' qu' c' n' s' j'",
    ),
    (
        "hu",
        "Hungarian",
        "a az és hogy nem is egy van volt ez meg de csak már el mint ha még vagy azt ki kell fel \
         lehet pedig mert sem akkor minden után szerint között ezt lesz majd olyan így amely aki \
         nagyon úgy itt ott",
    ),
    (
        "id",
        "Indonesian",
        "yang dan di itu dengan untuk dari dalam ini pada tidak adalah akan ke oleh atau juga \
         sebagai karena ada telah dapat lebih saya kami mereka kita bahwa bisa secara tersebut \
         antara",
    ),
    (
        "it",
        "Italian",
        "il lo la i gli le di del dello della dei delle degli un una e in a da dal dalla al alla ai \
         alle che è per con non si su sul sulla come più o ma sono questo questa nel nella anche ha \
         essere stato fra tra se cui ed sua suo loro ci quando ogni deve può l' un' dell' all' \
         nell' dall' sull'",
    ),
    // With those of the text that stands for a missing one: "Lorem ipsum dolor sit amet".
    (
        "la",
        "Latin",
        "et in non ut sed est ad cum ac vel quis nec per ex sit atque qui quod si aut enim ab neque \
         nunc eu id at amet lorem ipsum dolor consectetur elit eget nulla justo tempor ante quam \
         tellus nibh sem risus lacus erat eros diam orci velit labore dolore",
    ),
    (
        "nb",
        "Norwegian",
        "og at det i en som på er av for med den til et om har ikke de fra så kan ved eller var men \
         skal seg sin der hvor etter over også under vi han hun da når nå dem denne dette mellom \
         hadde blir ble alle andre mye være deres",
    ),
    (
        "nl",
        "Dutch",
        "de het een en van in is dat op te voor met zijn niet aan er om ook als dan maar bij of \
         door naar uit die dit deze wordt worden was heeft hebben kan ze hij tot over meer al nog \
         wel geen je wij moet zal zich haar hun",
    ),
    (
        "pl",
        "Polish",
        "i w na z że się do nie jest to o jak po od za dla przez są co ale ich oraz czy tym by być \
         już jego tak może które który która lub pod przy tego będzie został ma a ze więc także \
         tylko jednak bez między",
    ),
    (
        "pt",
        "Portuguese",
        "o a os as de do da dos das um uma e em no na nos nas que é por com para se não ao aos à \
         seu sua como mais ou mas foi são ser pelo pela entre quando muito sem também até este esta \
         isso ele ela tem já está há às num numa sobre depois nem seus suas esse essa",
    ),
    (
        "ro",
        "Romanian",
        "și şi în de la cu pe din a o un este care sunt că nu se mai pentru ca să au fost sau prin \
         al ale ai fi lui dar după ei ce acest această între cele cel unei unui către fără doar \
         până lor poate dintre",
    ),
    (
        "sv",
        "Swedish",
        "och att det i en som på är av för med den till ett om har inte de från så kan vid eller \
         var men ska sig sin där efter över även under skall vi han hon då när nu dem denna detta \
         mellan hade blir måste alla andra mycket",
    ),
    (
        "tr",
        "Turkish",
        "ve bir bu için ile de da olarak olan en gibi daha çok ne var o kadar sonra ise ya veya her \
         ki ancak göre değil olduğu tarafından ama hem iki nasıl kendi üzerinde şu içinde diye",
    ),
];

/// Codes for a language that has its words under another code.
const OTHER_CODES: [(&str, &str); 3] = [("nn", "nb"), ("no", "nb"), ("ms", "id")];

/// A text has at least so many words of the other language, ...
const LEAST: usize = 6;
/// ... so many different ones, ...
const LEAST_DIFFERENT: usize = 4;
/// ... one of them in so many words, ...
const ONE_IN: usize = 5;
/// ... and so many times as many as of its declared language.
const TIMES: usize = 3;

/// The number of a language in Latin letters whose words are known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Known(usize);

impl Known {
    /// The language of a tag such as `en-US`.
    pub fn of_tag(tag: &str) -> Option<Known> {
        let code = tag.split('-').next()?.to_ascii_lowercase();
        let other = OTHER_CODES.iter().find(|(other, _)| *other == code);
        let code = other.map_or(code.as_str(), |(_, code)| code);
        LANGUAGES
            .iter()
            .position(|(own, ..)| *own == code)
            .map(Known)
    }
}

/// Languages that have the same number of words in a text, as Danish and Norwegian often do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Likely(u32);

impl Likely {
    /// Their names, for a report.
    pub fn names(self) -> String {
        let own = LANGUAGES.iter().enumerate();
        let own = own.filter(|(number, _)| self.0 >> number & 1 == 1);
        own.map(|(_, (_, name, _))| *name)
            .collect::<Vec<_>>()
            .join(" or ")
    }
}

/// The words of all languages with a bit for each language that has them.
fn words() -> &'static FastMap<&'static str, u32> {
    static WORDS: OnceLock<FastMap<&str, u32>> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut words = FastMap::default();
        for (number, (_, _, own)) in LANGUAGES.iter().enumerate() {
            for word in own.split_whitespace() {
                *words.entry(word).or_default() |= 1 << number;
            }
        }
        words
    })
}

/// Counts the small words of a text.
#[derive(Default)]
pub struct Words {
    all: usize,
    /// The languages of each small word, and how often it is there.
    small: Vec<(&'static str, u32, usize)>,
    word: String,
}

impl Words {
    pub fn add(&mut self, c: char) {
        if c.is_ascii_alphabetic() {
            self.word.push(c.to_ascii_lowercase());
        } else if c.is_alphabetic() {
            self.word.extend(c.to_lowercase());
        } else if matches!(c, '\'' | '\u{2019}') && !self.word.is_empty() {
            self.word.push('\'');
            self.end_word();
        } else if c != '\u{ad}' {
            self.end_word();
        }
    }

    fn end_word(&mut self) {
        if self.word.is_empty() {
            return;
        }
        self.all += 1;
        if let Some((&word, &languages)) = words().get_key_value(self.word.as_str()) {
            self.count(word, languages, 1);
        }
        self.word.clear();
    }

    /// Adds those of a text that comes after this one.
    pub fn append(&mut self, mut next: Words) {
        self.end_word();
        next.end_word();
        self.all += next.all;
        for (word, languages, count) in next.small {
            self.count(word, languages, count);
        }
    }

    fn count(&mut self, word: &'static str, languages: u32, times: usize) {
        match self.small.iter_mut().find(|(own, ..)| *own == word) {
            Some((.., count)) => *count += times,
            None => self.small.push((word, languages, times)),
        }
    }

    /// The language of the text, if it is clearly another one than the declared one.
    pub fn other_than(&mut self, declared: Known) -> Option<Likely> {
        self.end_word();
        if self.all < LEAST || self.small.len() < LEAST_DIFFERENT {
            return None;
        }
        let mut counts = [(0, 0); LANGUAGES.len()];
        for &(_, mut languages, count) in &self.small {
            // Most words belong to only one or two languages.
            while languages != 0 {
                let (all, different) = &mut counts[languages.trailing_zeros() as usize];
                *all += count;
                *different += 1;
                languages &= languages - 1;
            }
        }
        let &best = counts.iter().max()?;
        let (all, different) = best;
        let is_clear = all >= LEAST
            && different >= LEAST_DIFFERENT
            && all * ONE_IN >= self.all
            && all >= TIMES * counts[declared.0].0;
        let likely = counts.iter().enumerate().filter(|(_, own)| **own == best);
        is_clear.then(|| Likely(likely.fold(0, |all, (number, _)| all | 1 << number)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(tag: &str, text: &str) -> Option<String> {
        let mut words = Words::default();
        text.chars().for_each(|c| words.add(c));
        words.other_than(Known::of_tag(tag)?).map(Likely::names)
    }

    /// One sentence for each language.
    const TEXTS: &[(&str, &str)] = &[
        ("ca", "L'arbre és al costat de la casa, i cada dia hi ha una persona que li porta aigua amb un cubell, però no quan plou."),
        ("cs", "Strom stojí vedle domu a každý den mu někdo nosí vodu, ale když prší, tak to není nutné, protože voda je v zemi a také na listech."),
        ("da", "Træet står ved siden af huset, og hver dag er der en, som giver det vand, men ikke når det regner, for så har det vand nok."),
        ("de", "Der Baum steht neben dem Haus, und jeden Tag bringt ihm jemand Wasser, aber nicht, wenn es regnet, denn dann hat er genug von dem Wasser."),
        ("en", "The tree is next to the house, and every day somebody brings it water, but not when it rains, because then it has enough of it."),
        ("es", "El árbol está al lado de la casa, y todos los días alguien le lleva agua, pero no cuando llueve, porque entonces ya tiene toda la que necesita."),
        ("fi", "Puu on talon vieressä, ja joku tuo sille vettä joka päivä, mutta ei silloin kun sataa, sillä silloin se on jo saanut sitä ja se on märkä."),
        ("fr", "L'arbre est à côté de la maison, et chaque jour quelqu'un lui apporte de l'eau, mais pas quand il pleut, car il en a alors assez."),
        ("hu", "A fa a ház mellett áll, és minden nap valaki vizet hoz neki, de nem akkor, ha esik az eső, mert akkor már van elég vize."),
        ("id", "Pohon itu ada di samping rumah, dan setiap hari ada orang yang membawa air untuk pohon itu, tetapi tidak pada hari hujan karena airnya telah cukup."),
        ("it", "L'albero è accanto alla casa, e ogni giorno qualcuno gli porta dell'acqua, ma non quando piove, perché allora ne ha già a sufficienza per la sua sete."),
        ("la", "Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua."),
        ("nb", "Treet står ved siden av huset, og hver dag er det noen som gir det vann, men ikke når det regner, for da har det nok vann."),
        ("nl", "De boom staat naast het huis, en elke dag brengt iemand hem water, maar niet als het regent, want dan heeft hij er genoeg van."),
        ("pl", "Drzewo stoi obok domu i ktoś codziennie przynosi mu wodę, ale nie wtedy, kiedy pada deszcz, bo wtedy ma jej dość i to nie jest potrzebne, a ziemia jest mokra."),
        ("pt", "A árvore está ao lado da casa, e todos os dias alguém lhe leva água, mas não quando chove, porque então já tem toda a que precisa."),
        ("ro", "Copacul este lângă casă și în fiecare zi cineva îi aduce apă, dar nu când plouă, pentru că atunci are destulă și nu mai este nevoie de alta."),
        ("sv", "Trädet står bredvid huset, och varje dag är det någon som ger det vatten, men inte när det regnar, för då har det redan fått det."),
        ("tr", "Ağaç evin yanında ve her gün biri ona su getiriyor, ama yağmur yağdığında değil, çünkü o zaman su çok ve daha fazlası bir sorun olarak kalıyor."),
    ];

    #[test]
    fn each_language_is_known_by_its_words() {
        for (code, text) in TEXTS {
            assert_eq!(found(code, text), None, "{code}");
            let declared = if *code == "en" { "de" } else { "en-GB" };
            let name = match *code {
                "da" => "Danish or Norwegian",
                code => LANGUAGES[Known::of_tag(code).unwrap().0].1,
            };
            assert_eq!(found(declared, text).as_deref(), Some(name), "{code}");
        }
        assert_eq!(TEXTS.len(), LANGUAGES.len());
    }

    /// These are close to each other, so a text in one has many words of the other.
    #[test]
    fn close_languages_are_not_told_apart() {
        let text = |code: &str| TEXTS.iter().find(|(own, _)| *own == code).unwrap().1;
        for (declared, code) in [("da", "nb"), ("no", "da"), ("nn", "nb"), ("ms", "id")] {
            assert_eq!(found(declared, text(code)), None, "{declared} {code}");
        }
    }

    #[test]
    fn some_words_are_not_enough() {
        for text in [
            "",
            "Ceci n'est pas une pipe",
            "The painting is called Les Demoiselles d'Avignon and it is in New York.",
            "María de la Cruz, Juan de los Santos, José de la Torre, Ana de la Vega, Luis de la Fuente, Rosa de la Paz",
            "Quercus robur, Quercus ilex, Fagus sylvatica, Tilia cordata, Acer campestre, Ulmus glabra, Alnus incana, Salix alba",
        ] {
            assert_eq!(found("en", text), None, "{text}");
        }
        assert_eq!(found("eu", TEXTS[4].1), None);
    }

    #[test]
    fn the_languages_have_an_order_and_no_word_twice() {
        assert!(LANGUAGES.is_sorted_by_key(|(code, ..)| code));
        for (code, _, own) in LANGUAGES {
            let mut words: Vec<_> = own.split_whitespace().collect();
            words.sort_unstable();
            let all = words.len();
            words.dedup();
            assert_eq!(words.len(), all, "{code}");
            assert!(
                words.iter().all(|word| word.to_lowercase() == *word),
                "{code}"
            );
        }
    }
}
