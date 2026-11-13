//! The catalogue: four original web serials, each with a handful of chapters. In a real reader
//! this would come from a feed; Taishan keeps the demo self-contained so it runs offline.

pub struct Chapter {
    pub title: &'static str,
    pub body: &'static str,
}

pub struct Novel {
    pub id: &'static str,
    pub title: &'static str,
    pub author: &'static str,
    pub genre: &'static str,
    pub blurb: &'static str,
    pub status: &'static str,
    /// OKLCH hue for the cover gradient.
    pub hue: f32,
    pub updated: &'static str,
    pub chapters: &'static [Chapter],
}

impl Novel {
    pub fn words(&self) -> usize {
        self.chapters
            .iter()
            .map(|c| c.body.split_whitespace().count())
            .sum()
    }

    pub fn chapter_words(&self, chapter: usize) -> usize {
        self.chapters
            .get(chapter)
            .map_or(0, |c| c.body.split_whitespace().count())
    }

    pub fn minutes(&self, chapter: usize) -> usize {
        self.chapter_words(chapter).div_ceil(220).max(1)
    }
}

pub const NOVELS: &[Novel] = &[
    Novel {
        id: "lantern",
        title: "The Lantern Keepers",
        author: "Nia Vale",
        genre: "Fantasy",
        blurb: "Every lighthouse on the Salt Coast burns a memory instead of oil. When the light at \
                Harrow Point goes dark, apprentice keeper Sera Venn must walk into the fog and \
                relight it with a memory she has spent nine years trying to forget.",
        status: "Ongoing · Book one",
        hue: 62.0,
        updated: "Updated 2 hours ago",
        chapters: &[
            Chapter {
                title: "The Light That Remembered",
                body: "\
The lantern at Harrow Point did not burn oil. Sera knew that before she could read the brass \
plate bolted to its pedestal, before she could climb the last twelve steps without counting \
them. She had counted them anyway. Ninety-nine, one hundred, one hundred and one.\n\n\
Her master waited at the top with his back to the sea. Keeper Osric was a tall man made taller \
by the tower, and he held the unlit wick between two fingers as if it were a small animal that \
might bite. Below them the evening ferry cut a white seam toward the mainland.\n\n\
\"You are late,\" he said.\n\n\
\"The bridge was up.\" Sera set down her satchel. Inside, wrapped in a tea towel, was a memory \
she had stolen from her mother's garden: the smell of rain on warm stone, the summer she was \
nine. It was a good memory. It was the only one she could spare.\n\n\
Osric turned. In the grey light his face looked like something the sea had worn down. \"We do \
not light it because we need light,\" he said. \"We light it because the coast needs to remember \
that we are here. A dark lantern is a door left open.\"\n\n\
He held out the wick. Sera took it, and felt the tower lean toward her, listening.",
            },
            Chapter {
                title: "What the Fog Keeps",
                body: "\
Fog came off the water at midnight, thick as unspun wool. It swallowed the ferry, the breakwater, \
the lights of the village one by one, until Harrow Point stood alone in a white room with no \
walls.\n\n\
Sera lit the lantern at the second bell. The flame caught blue, then amber, then settled into a \
color she had no name for. The memory went with it: rain on stone, her mother laughing somewhere \
behind her, a summer that had already ended.\n\n\
The light reached out. The fog reached back.\n\n\
Something tapped the window. Not wind, not rain. A patient tapping, three times, then three \
again. Sera pressed her palm to the cold glass and the fog pressed back, and for one impossible \
moment she saw a street she had never walked, lanterns hanging from iron hooks, and a figure in \
a grey coat looking up at her as if she were the one who was lost.\n\n\
She wrote it in the log because Osric had told her to log everything. “One figure, grey coat, \
north window, no boat.” Her hand shook. Outside, the tapping stopped.\n\n\
In the morning the fog was gone and the ferry was late, and the village below had one more \
house than it had the night before.",
            },
            Chapter {
                title: "A Door Left Open",
                body: "\
Osric read the log twice. Then he took it to the stove and fed it to the fire, page by page, \
without hurrying.\n\n\
\"You saw the Grey Keeper,\" he said at last. It was not a question.\n\n\
\"I saw a man in the fog.\"\n\n\
\"That is what the Grey Keeper is.\" He sat down heavily. For the first time since she had come \
to the tower, Sera thought he looked afraid. \"There were seven of us once. Seven lanterns \
between the cape and the narrows. Now there are three, and the fog grows a little every year.\"\n\n\
Sera thought of the extra house in the village. Its windows had been dark, but the garden had \
been tended. The gate had opened when she walked past, though there had been no wind.\n\n\
\"What happened to the other four?\" she asked.\n\n\
Osric did not answer. He unlocked a drawer in the pedestal, took out a small brass key, and set \
it on the table between them. \"When I am gone,\" he said, \"you will want to know which door \
the lantern is keeping shut. That key opens the door. Do not use it until you have to.\"\n\n\
That night Sera dreamed of rain on warm stone without remembering why.",
            },
            Chapter {
                title: "The Coast Answers",
                body: "\
By the third night the fog had reached the village. It lay in the streets like milk, and the \
fishermen came home early, and the children were kept indoors after dark. The extra house had \
acquired a lamp in its window. No one would say who lived there.\n\n\
Sera carried the key in her pocket. It was heavier than a key should be.\n\n\
The Grey Keeper came to the tower at the second bell. She saw him through the glass: grey coat, \
grey hat, a face like a page turned away. He raised one hand, not threatening, almost polite.\n\n\
“Open,” said a voice that was not a voice. It came from the fog, from the floor, from the space \
between her own heartbeats. “Open. Let the coast remember us.”\n\n\
Sera put her hand on the door. The key was warm now, and the lantern behind her guttered. She \
thought of her mother's garden. She thought of the summer she had given away, and of the small \
barren place it had left behind.\n\n\
Then she thought of the extra house, and the lamp in its window, and the way the gate had \
opened for her.\n\n\
She turned the key. The door swung inward, and the fog came in like a tide.",
            },
        ],
    },
    Novel {
        id: "signal",
        title: "Signal & Static",
        author: "Ivo Marchetti",
        genre: "Sci-fi mystery",
        blurb: "A late-night radio host starts receiving calls from a town that was evacuated \
                forty years ago. The signal is getting stronger. So is the voice on the other end.",
        status: "Ongoing · Book one",
        hue: 250.0,
        updated: "Updated yesterday",
        chapters: &[
            Chapter {
                title: "Dead Air",
                body: "\
The call came in at 2:14 in the morning, which was the hour reserved for the lonely, the \
insomniac, and the occasional wrong number. Jonah had been doing the graveyard shift at KZED \
for six years. He knew the sound of all three.\n\n\
\"You're on Night Lines,\" he said. \"What's your name?\"\n\n\
\"Mara.\" The voice was young, possibly a girl, and very calm. \"I'm calling from Vess.\"\n\n\
Jonah's hand stopped over the console. Vess had been evacuated in 1984 after the mill fire. \
The town was still on the map, but only as a grey smudge and a footnote. There was no exchange \
there. There hadn't been for forty years.\n\n\
\"That's a long-distance call,\" he said, because it was easier than asking how.\n\n\
\"It's local,\" Mara said. \"I can see your tower from my window. The red light.\"\n\n\
He looked up. Through the studio glass, past the parking lot, past the black ridge of the \
hills, something red was blinking. The tower had been dark for three days.\n\n\
\"Mara,\" he said carefully, \"is there anyone else there with you?\"\n\n\
The line clicked. Then, very softly, she began to sing.",
            },
            Chapter {
                title: "A Town on the Dial",
                body: "\
The station manager laughed when Jonah brought him the tape. Then he stopped laughing and \
played it again with the lights on.\n\n\
\"It's a prank,\" he said. \"Some kid with a transmitter and too much time.\"\n\n\
\"She knew about the light.\"\n\n\
\"Everyone knows about the light. It's the tallest thing for thirty miles.\"\n\n\
But the light had been out for three days, and the tape held something else: under Mara's song, \
so faint that Jonah had needed headphones to hear it, a second voice counted backward from \
forty. It reached zero, paused, and began again.\n\n\
That evening Jonah drove to the county archive. The evacuation records filled two boxes. Most \
were inventories: houses, livestock, the contents of the mill. One folder was sealed with tape \
that had gone brittle and yellow.\n\n\
Inside was a list of names. Thirty-one residents. Twenty-nine had been accounted for. At the \
bottom, in a clerk's careful hand: “Mara Vess, age eleven. Never found.”\n\n\
He read it three times. The radio in his car hissed all the way home.",
            },
            Chapter {
                title: "The Night Lines",
                body: "\
Mara called again the next night, and the next. She talked about small things: the way the \
streetlights hummed, the cat that slept on the post office steps, the radio her father had \
built from a kit. She never seemed frightened. That was the worst part.\n\n\
\"Why do you keep calling me?\" Jonah asked on the fourth night.\n\n\
\"Because you answer.\"\n\n\
\"There are other stations.\"\n\n\
\"No,\" she said. \"There aren't. Not here.\"\n\n\
He started recording every call. Between them he studied the old maps. Vess had been a company \
town, built around the mill, with one road in and one road out. The road had been rerouted when \
the highway went through. The town itself had never been demolished. There had been no need.\n\n\
On the fifth night, Mara asked him to do something.\n\n\
\"Turn off the transmitter,\" she said. \"Just for a minute. I want to hear what's underneath.\"\n\n\
\"That's against about nine rules.\"\n\n\
\"Please.\"\n\n\
Jonah looked at the console, then at the tape reels, then at the red light above the hills that \
had not existed yesterday.\n\n\
He reached for the switch.",
            },
            Chapter {
                title: "Underneath",
                body: "\
The silence lasted four seconds. In it Jonah heard the building breathe, the fluorescent tube \
tick, the blood in his own ears. Then the studio speakers woke without being told to and played \
a sound he had never heard: not static, not music, but a town. Cars. A dog. Wind through a \
chain-link fence. Somewhere a woman called a child in for dinner.\n\n\
It was Vess, on the night of the fire. It was every night of Vess, layered on top of itself.\n\n\
He turned the transmitter back on too fast and the console sparked. When his ears stopped \
ringing, the phone was ringing too.\n\n\
\"You heard it,\" Mara said. She sounded happy for the first time. \"You heard us.\"\n\n\
\"What are you?\"\n\n\
\"We're still here. We've been here the whole time.\" A pause, and then the sound of a door \
closing somewhere far away. \"The tower keeps us. The red light. When it goes dark, we get \
smaller.\"\n\n\
Jonah looked at his hands. They were shaking.\n\n\
\"I can't keep the tower on,\" he said. \"It isn't mine.\"\n\n\
\"Then find the people who say it is,\" Mara said. \"Tell them the town wants to be put back \
on the map.\"\n\n\
The line went dead. Outside, the red light was blinking in a rhythm he recognized: three short, \
three long, three short. The signal every coast in the world knew by heart.",
            },
        ],
    },
    Novel {
        id: "salt",
        title: "A Court of Salt",
        author: "Ren Okafor",
        genre: "Political fantasy",
        blurb: "The tide has not come in for seven years. In a city built on salt, the Duchess \
                auctions the sea itself, and a clerk named Adde discovers who has been buying it.",
        status: "Ongoing · Book one",
        hue: 165.0,
        updated: "Updated 3 days ago",
        chapters: &[
            Chapter {
                title: "Seven Years of Low Water",
                body: "\
In the seventh year of the low tide, the harbor of Ostraça had become a staircase. Adde walked \
down it every morning: twenty-two steps of green stone where boats had once tied up, then mud, \
then the ribs of a ship no one could afford to move. The sea itself was a rumor beyond the \
breakwater.\n\n\
The Ministry of Tides occupied a narrow building at the top of the steps. It had been built for \
a staff of forty. Nine of them remained.\n\n\
\"The auction is at noon,\" said the Under-Secretary, without looking up. \"You will record the \
lots. In ink, Adde, not pencil. The Duchess has views about pencil.\"\n\n\
Adde collected the ledger. It was a beautiful object, bound in salt-cured leather, the pages \
ruled in faint blue. For three hundred years it had recorded the rise and fall of the water. The \
last entry was seven years old.\n\n\
\"What is she selling?\" Adde asked.\n\n\
The Under-Secretary smiled, which was never a good sign. \"What do you think the sea is worth?\"\n\n\
Outside, the bell began to ring noon.",
            },
            Chapter {
                title: "The Auction",
                body: "\
The buyers filled the long room. They came from the hill houses, from the islands, from \
countries whose names Adde knew only from the shipping registers. They wore salt-white gloves \
and spoke in low voices, and none of them looked at the empty harbor.\n\n\
The Duchess entered without ceremony. She was old, and thin, and carried a small glass vial.\n\n\
\"Ladies and gentlemen,\" she said. \"You have come for water.\"\n\n\
A murmur. She uncorked the vial and held it up. A single drop of seawater caught the light.\n\n\
\"The last of the deep current,\" she said. \"The sea has withdrawn from Ostraça, as you know. \
What you may not know is that it has not withdrawn from the world. It has simply found other \
customers. A tide is not a thing, my friends. It is a contract.\"\n\n\
She named a price. It was absurd. She named another, and the room went quiet.\n\n\
Adde wrote it all down, ink not pencil, and noticed something the Duchess did not: each buyer \
signed a separate page, and each page carried the same small seal in the corner. A wave inside \
a circle. Not a merchant house. A ministry.\n\n\
The bidding began. The drop of seawater sat in its vial like a patient eye.",
            },
            Chapter {
                title: "The Clerk's Ledger",
                body: "\
That night Adde copied the auction pages by candlelight. Copying was not strictly allowed. \
Neither was noticing things, in the Ministry of Tides, but the Under-Secretary had been noticing \
them for years and had not yet been dismissed, so Adde judged the risk acceptable.\n\n\
The seals matched. All eleven of them. And beneath the seal, so faint that only a candle held \
at an angle revealed it, a second mark: the anchor-and-stars of the Ministry itself.\n\n\
The Ministry was buying the sea back from itself.\n\n\
Adde sat very still for a long time. The ledger's last true entry had been made by a clerk named \
Hessa Vane, in a hand that sloped left like a ship in wind. Hessa had been promoted, then \
transferred, then forgotten. Adde had seen her name in the archive, on a box no one had opened \
in a decade.\n\n\
The box was in the basement, under the tide charts. It contained one key, one letter, and a map \
of the harbor as it had been before the water left.\n\n\
The letter began: “If you are reading this, the sea is still gone. I am sorry. It was never \
ours to sell.”\n\n\
Adde turned the page. Outside, for the first time in seven years, it began to rain.",
            },
        ],
    },
    Novel {
        id: "tea",
        title: "Tea at the End of the World",
        author: "Mira Fen",
        genre: "Cozy fantasy",
        blurb: "The last teahouse before the edge of the map serves a blend for every traveler. \
                Today, three strangers arrive with the same order and no memory of why.",
        status: "Complete · 24 chapters",
        hue: 25.0,
        updated: "Completed last month",
        chapters: &[
            Chapter {
                title: "The Last Pot",
                body: "\
The teahouse stood where the road ran out of ideas. Beyond it the fields became a pale gold \
nothing, and beyond that, if you believed the signs, the world simply ended. Travelers stopped \
here. Most of them didn't know why.\n\n\
Wren had kept the house for eleven years. She had inherited it from a woman named Bel, who had \
inherited it from a woman named Ess, who had left no instructions beyond a recipe box and a \
single sentence pinned to the door: “Tea first. Questions later.”\n\n\
The bell rang at four o'clock.\n\n\
Three travelers came in together, though they had arrived separately: a courier with a battered \
satchel, a soldier out of uniform, and a child carrying a jar of river water. They sat at \
different tables. They ordered the same tea, a blend Wren had never made before, whose recipe \
she found in the box on a card that had not been there that morning.\n\n\
She measured the leaves. Outside, the gold nothing moved like a slow tide.\n\n\
\"Will there be sugar?\" asked the soldier.\n\n\
\"There will be,\" Wren said, and wondered why that made all three of them cry.",
            },
            Chapter {
                title: "Three Cups",
                body: "\
The courier spoke first. His name was Alain and he had been walking for nine days toward a \
delivery address that kept changing. \"I keep thinking I've forgotten the parcel,\" he said. \
\"But I check, and it's there. It's the address I can't hold on to.\"\n\n\
The soldier said her name was Petra. She had left the army after a battle she could not \
describe. \"I remember the smoke,\" she said. \"I remember the sound. I don't remember what \
we were fighting for. Isn't that strange?\"\n\n\
The child said nothing. She held the jar of river water in both hands and looked at Wren with \
an expression that was not quite fear.\n\n\
Wren poured the tea. It was amber, and it smelled of the rain that falls just before the first \
frost. Each cup tasted different: of home, of a road, of a promise. That was the teahouse's \
trade. The blend found what you had lost and gave it back for as long as the cup was warm.\n\n\
The courier began to remember a letter. The soldier began to remember a name. The child set \
down her jar and said, \"I'm supposed to give this to the sea.\"\n\n\
Wren looked past the window. The gold nothing had come closer.",
            },
            Chapter {
                title: "The Sea, Remembered",
                body: "\
There had been a sea here once. Wren knew that; every child did. The teahouse had been built on \
a cliff above it, and the cliff was still there, though the water had gone a long way out and \
never come back. The jar was ordinary river water. The child had carried it for seventy miles \
because someone had told her it was the last of the sea.\n\n\
\"Who told you?\" Wren asked.\n\n\
The child pointed to the window.\n\n\
The courier found his address written inside his own glove. The soldier remembered the name of \
the person she had been fighting to come home to. Neither of them asked how. That was not how \
the teahouse worked.\n\n\
Wren took the jar to the cliff path at sunset. The gold nothing had reached the fence. When she \
opened the jar, the water stayed where it was, a small round mirror, and for a moment she saw \
gulls and a boat and a town that had not existed for years.\n\n\
Then the child took her hand. \"We can't put it back,\" she said. \"It's the remembering that \
matters.\"\n\n\
They walked back together. The teahouse lights were on. Three cups sat cooling on the tables, \
and the bell above the door was ringing, though there was no wind.",
            },
        ],
    },
];
