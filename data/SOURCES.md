# Data sources

`words/*.txt` are frequency lists computed by `tools/build_words.py` from the text of
these books, published by Standard Ebooks and dedicated to the public domain (CC0 1.0):
The Time Machine, The War of the Worlds, The Adventures of Sherlock Holmes, The Call of the
Wild, Pride and Prejudice, Frankenstein, Alice's Adventures in Wonderland, Treasure Island,
Dracula, The Great Gatsby, The Man Who Was Thursday, A Princess of Mars, The Mysterious
Affair at Styles, Red Harvest, A Room with a View.

`themes/*.toml` are original to this project.

`quotes/english.tsv` holds verbatim paragraphs (typographic quotes and dashes made plain ASCII)
picked by `tools/build_quotes.py` from twelve of those books, limited to authors who died more
than 70 years ago.

`code/*.txt` are small snippets of common programs written for this project. `tools/check_code.py`
compiles or parses each one.

`breach/*.toml` are missions written for this project.

`cadence/*.toml` are tracks: the music (chords and patterns for clackr's own synthesizer) was written for
this project. The words are public domain: Robert Louis Stevenson (died 1894), Christina Rossetti (1894),
Emily Dickinson (1886, in the edition of 1891), William Blake (1827) and Mihai Eminescu (1889, without
diacritics).
