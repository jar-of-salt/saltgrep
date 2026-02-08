## Motivation

On the final stretch of my year-eve of starting graduate education, I am looking for 
projects to get back in touch with more formalized computational thinking, software 
(and their theoretical underpinnings), and building my own capabilities and interests
in the sphere of computer science.

For my first project this year, I contributed to libgit2, porting the octopus 
merge strategy over to their merge backend. My next step over there might be to
contribute ORT-merge support.

In the meantime, the ripgrep project caught my eye, and it occurred to me that I 
have no earthly clue how regex matchers are implemented. Revelations about NFAs,
building (and re-building, repeatedly) a lexer, parser, and compiler, and 
many-many-many lessons about Rust later, and I have managed to create an ASCII regex
matcher. What I like about this project is that it allows me to dip into very many
diverse corners of computer science. Can I make this work with UTF8? Can I make it
concurrent? Parallelized? Can I make it search for files over ssh? The list of questions
is something I am growing every single day.

## GexMachine - NFA-based regex matcher

The NFA-based matcher seemed the most immediately interesting (and easy) to implement, 
so I targeted that first. 

12/14/25: added NFA transition rules for whitespace, digit, word characters 
