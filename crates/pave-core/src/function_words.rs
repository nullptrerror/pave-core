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
        let primary = tag.split('-').next()?;
        let code = OTHER_CODES
            .iter()
            .find(|(other, _)| other.eq_ignore_ascii_case(primary))
            .map_or(primary, |(_, code)| code);
        LANGUAGES
            .iter()
            .position(|(own, ..)| own.eq_ignore_ascii_case(code))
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

/// Maximum byte length buffered on the stack for candidate function words (every entry in
/// [`LANGUAGES`] is at most 11 UTF-8 bytes).
const MAX_WORD_BUF: usize = 16;

struct WordTable {
    map: FastMap<&'static [u8], (u16, u32)>,
    max_len: usize,
}

/// Bitset words tracking distinct small word IDs in a `Words` accumulator (covers up to
/// `24 * 64 = 1536` distinct function words across `LANGUAGES`).
const SEEN_WORDS: usize = 24;

/// The words of all languages with a dense id and a bit for each language that has them.
fn words() -> &'static WordTable {
    static WORDS: OnceLock<WordTable> = OnceLock::new();
    WORDS.get_or_init(|| {
        let mut map: FastMap<&'static [u8], (u16, u32)> = FastMap::default();
        let mut next_id = 0u16;
        let mut max_len = 0usize;
        for (number, (_, _, own)) in LANGUAGES.iter().enumerate() {
            for word in own.split_whitespace() {
                debug_assert!(word.len() <= MAX_WORD_BUF);
                max_len = max_len.max(word.len());
                let entry = map.entry(word.as_bytes()).or_insert_with(|| {
                    let id = next_id;
                    next_id += 1;
                    (id, 0)
                });
                entry.1 |= 1 << number;
            }
        }
        assert!((next_id as usize) < SEEN_WORDS * 64);
        WordTable { map, max_len }
    })
}

/// Counts the small words of a text.
#[derive(Default)]
pub struct Words {
    all: usize,
    /// Distinct small words `(id, language_mask)` seen so far.
    unique: Vec<(u16, u32)>,
    /// Bitset of distinct small word IDs currently present in `unique`.
    seen: [u64; SEEN_WORDS],
    /// Per-language `(total_matches, distinct_matches)` updated incrementally.
    counts: [(usize, usize); LANGUAGES.len()],
    buf: [u8; MAX_WORD_BUF],
    len: u8,
    overflow: bool,
}

impl Words {
    #[inline]
    fn push_byte(&mut self, b: u8) {
        if !self.overflow {
            let len = self.len as usize;
            if len < MAX_WORD_BUF {
                self.buf[len] = b;
                self.len = (len + 1) as u8;
            } else {
                self.overflow = true;
            }
        }
    }

    #[inline]
    fn push_bytes(&mut self, bytes: &[u8]) {
        if !self.overflow {
            let len = self.len as usize;
            if len + bytes.len() <= MAX_WORD_BUF {
                self.buf[len..len + bytes.len()].copy_from_slice(bytes);
                self.len = (len + bytes.len()) as u8;
            } else {
                self.overflow = true;
            }
        }
    }

    pub fn add(&mut self, c: char) {
        if c.is_ascii_alphabetic() {
            self.push_byte(c.to_ascii_lowercase() as u8);
        } else if c.is_alphabetic() {
            let mut enc = [0u8; 4];
            for lc in c.to_lowercase() {
                self.push_bytes(lc.encode_utf8(&mut enc).as_bytes());
            }
        } else if matches!(c, '\'' | '\u{2019}') && (self.len > 0 || self.overflow) {
            self.push_byte(b'\'');
            self.end_word();
        } else if c != '\u{ad}' {
            self.end_word();
        }
    }

    /// Feeds a whole text slice, using a tight ASCII byte loop when possible.
    pub fn add_str(&mut self, s: &str) {
        if s.is_ascii() {
            let table = words();
            for &b in s.as_bytes() {
                if b.is_ascii_alphabetic() {
                    self.push_byte(b | 0x20);
                } else if b == b'\'' && (self.len > 0 || self.overflow) {
                    self.push_byte(b'\'');
                    self.end_word_with(table);
                } else if self.len > 0 || self.overflow {
                    self.end_word_with(table);
                }
            }
        } else {
            for c in s.chars() {
                self.add(c);
            }
        }
    }

    /// Feeds one UTF-8 byte slice directly (fast-pathing single ASCII glyphs).
    #[inline]
    pub fn add_bytes(&mut self, bytes: &[u8]) {
        if bytes.len() == 1 && bytes[0] < 0x80 {
            let b = bytes[0];
            if b.is_ascii_alphabetic() {
                self.push_byte(b | 0x20);
            } else if b == b'\'' && (self.len > 0 || self.overflow) {
                self.push_byte(b'\'');
                self.end_word();
            } else if self.len > 0 || self.overflow {
                self.end_word();
            }
            return;
        }
        if bytes.is_ascii() {
            let table = words();
            for &b in bytes {
                if b.is_ascii_alphabetic() {
                    self.push_byte(b | 0x20);
                } else if b == b'\'' && (self.len > 0 || self.overflow) {
                    self.push_byte(b'\'');
                    self.end_word_with(table);
                } else if self.len > 0 || self.overflow {
                    self.end_word_with(table);
                }
            }
        } else if let Ok(s) = std::str::from_utf8(bytes) {
            for c in s.chars() {
                self.add(c);
            }
        }
    }

    #[inline]
    fn end_word(&mut self) {
        if self.len == 0 && !self.overflow {
            return;
        }
        self.end_word_with(words());
    }

    #[inline]
    fn end_word_with(&mut self, table: &WordTable) {
        self.all += 1;
        if !self.overflow {
            let len = self.len as usize;
            if len <= table.max_len {
                if let Some(&(id, languages)) = table.map.get(&self.buf[..len]) {
                    self.count_one(id, languages);
                }
            }
        }
        self.len = 0;
        self.overflow = false;
    }

    /// Clears all counts while keeping the backing allocation warm for reuse.
    pub fn clear(&mut self) {
        self.all = 0;
        for &(id, _) in &self.unique {
            self.seen[(id as usize) >> 6] = 0;
        }
        self.unique.clear();
        self.counts = [(0, 0); LANGUAGES.len()];
        self.len = 0;
        self.overflow = false;
    }

    /// Moves all counted words from `next` into `self`, leaving `next` empty with its allocation
    /// preserved for reuse.
    pub fn append_from(&mut self, next: &mut Words) {
        self.end_word();
        next.end_word();
        self.all += next.all;
        next.all = 0;
        for (dst, src) in self.counts.iter_mut().zip(&mut next.counts) {
            dst.0 += src.0;
            *src = (0, 0);
        }
        for (id, mut languages) in next.unique.drain(..) {
            let word_idx = (id as usize) >> 6;
            next.seen[word_idx] = 0;
            let bit = 1u64 << (id & 63);
            if (self.seen[word_idx] & bit) == 0 {
                self.seen[word_idx] |= bit;
                self.unique.push((id, languages));
                while languages != 0 {
                    self.counts[languages.trailing_zeros() as usize].1 += 1;
                    languages &= languages - 1;
                }
            }
        }
    }

    #[inline]
    fn count_one(&mut self, id: u16, mut languages: u32) {
        let word_idx = (id as usize) >> 6;
        let bit = 1u64 << (id & 63);
        if (self.seen[word_idx] & bit) == 0 {
            self.seen[word_idx] |= bit;
            self.unique.push((id, languages));
            while languages != 0 {
                let entry = &mut self.counts[languages.trailing_zeros() as usize];
                entry.0 += 1;
                entry.1 += 1;
                languages &= languages - 1;
            }
        } else {
            while languages != 0 {
                self.counts[languages.trailing_zeros() as usize].0 += 1;
                languages &= languages - 1;
            }
        }
    }

    /// The language of the text, if it is clearly another one than the declared one.
    pub fn other_than(&mut self, declared: Known) -> Option<Likely> {
        self.end_word();
        if self.all < LEAST || self.unique.len() < LEAST_DIFFERENT {
            return None;
        }
        let &best = self.counts.iter().max()?;
        let (all, different) = best;
        let is_clear = all >= LEAST
            && different >= LEAST_DIFFERENT
            && all * ONE_IN >= self.all
            && all >= TIMES * self.counts[declared.0].0;
        let likely = self
            .counts
            .iter()
            .enumerate()
            .filter(|(_, own)| **own == best);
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
            assert!(
                words.iter().all(|word| word.len() <= MAX_WORD_BUF),
                "{code}"
            );
        }
    }

    #[test]
    fn add_str_and_buffer_reuse_match_char_by_char() {
        let mut by_str = Words::default();
        let mut by_char = Words::default();
        for &(_, text) in TEXTS {
            by_str.clear();
            by_char.clear();
            by_str.add_str(text);
            text.chars().for_each(|c| by_char.add(c));
            assert_eq!(
                by_str.other_than(Known::of_tag("en").unwrap()),
                by_char.other_than(Known::of_tag("en").unwrap())
            );
        }
        let mut a = Words::default();
        let mut b = Words::default();
        a.add_str("supercalifragilisticexpialidocious l'eau de la maison ");
        b.add_str("et chaque jour elle est dans le jardin");
        a.append_from(&mut b);
        assert_eq!(b.all, 0);
        assert!(b.unique.is_empty());
        assert_eq!(
            a.other_than(Known::of_tag("en").unwrap())
                .map(Likely::names)
                .as_deref(),
            Some("French")
        );
    }
}
