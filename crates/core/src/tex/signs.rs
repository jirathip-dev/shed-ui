use super::Sign;

const GREEK: &str = "alpha α beta β gamma γ delta δ epsilon ϵ varepsilon ε zeta ζ eta η theta θ vartheta ϑ iota ι \
     kappa κ lambda λ mu μ nu ν xi ξ pi π varpi ϖ rho ρ varrho ϱ sigma σ varsigma ς tau τ upsilon υ phi ϕ varphi φ \
     chi χ psi ψ omega ω ell ℓ hbar ℏ imath ı jmath ȷ";

const PLAIN: &str = "Gamma Γ Delta Δ Theta Θ Lambda Λ Xi Ξ Pi Π Sigma Σ Upsilon Υ Phi Φ Psi Ψ Omega Ω infty ∞ \
     partial ∂ nabla ∇ forall ∀ exists ∃ nexists ∄ emptyset ∅ varnothing ∅ neg ¬ lnot ¬ top ⊤ bot ⊥ angle ∠ \
     triangle △ square □ Box □ blacksquare ■ prime ′ dagger † ddagger ‡ ldots … dots … cdots ⋯ dotsb ⋯ dotsc … \
     vdots ⋮ ddots ⋱ Re ℜ Im ℑ aleph ℵ wp ℘ degree ° star ⋆ checkmark ✓ lbrace { rbrace } langle ⟨ rangle ⟩ \
     lfloor ⌊ rfloor ⌋ lceil ⌈ rceil ⌉ vert | Vert ‖ lvert | rvert | lVert ‖ rVert ‖ backslash \\ flat ♭ sharp ♯";

const BINARY: &str = "times × cdot ⋅ div ÷ pm ± mp ∓ ast ∗ circ ∘ bullet ∙ oplus ⊕ ominus ⊖ otimes ⊗ odot ⊙ cup ∪ \
     cap ∩ setminus ∖ wedge ∧ land ∧ vee ∨ lor ∨ le ≤ leq ≤ leqslant ⩽ ge ≥ geq ≥ geqslant ⩾ ne ≠ neq ≠ ll ≪ gg ≫ \
     approx ≈ equiv ≡ sim ∼ simeq ≃ cong ≅ propto ∝ in ∈ notin ∉ ni ∋ subset ⊂ subseteq ⊆ supset ⊃ supseteq ⊇ \
     subsetneq ⊊ mid ∣ nmid ∤ parallel ∥ perp ⊥ vdash ⊢ dashv ⊣ models ⊨ to → rightarrow → leftarrow ← gets ← \
     leftrightarrow ↔ Rightarrow ⇒ Leftarrow ⇐ Leftrightarrow ⇔ implies ⟹ impliedby ⟸ iff ⟺ mapsto ↦ \
     longrightarrow ⟶ longleftarrow ⟵ uparrow ↑ downarrow ↓ hookrightarrow ↪ rightharpoonup ⇀ \
     rightleftharpoons ⇌ prec ≺ succ ≻ preceq ⪯ succeq ⪰ doteq ≐ triangleq ≜ coloneqq ≔ asymp ≍ bmod mod";

const LARGE: &str = "sum ∑ prod ∏ coprod ∐ int ∫ iint ∬ iiint ∭ oint ∮ bigcup ⋃ bigcap ⋂ bigoplus ⨁ bigotimes ⨂ \
     bigvee ⋁ bigwedge ⋀";

const NAMED: &str = "sin cos tan cot sec csc arcsin arccos arctan sinh cosh tanh coth exp log ln lg det dim ker deg \
     arg gcd hom Pr";

const LIMITS: &str = "lim max min sup inf limsup liminf argmax argmin";

const RAISED: &str = "0⁰1¹2²3³4⁴5⁵6⁶7⁷8⁸9⁹+⁺-⁻−⁻=⁼(⁽)⁾nⁿiⁱaᵃbᵇcᶜdᵈeᵉkᵏmᵐoᵒpᵖrʳsˢtᵗxˣyʸzᶻTᵀ′′";
const LOWERED: &str = "0₀1₁2₂3₃4₄5₅6₆7₇8₈9₉+₊-₋−₋=₌(₍)₎aₐeₑiᵢjⱼkₖmₘnₙoₒpₚrᵣsₛtₜuᵤvᵥxₓ";

fn find(table: &str, name: &str) -> Option<String> {
    let mut words = table.split_whitespace();
    while let (Some(key), Some(sign)) = (words.next(), words.next()) {
        if key == name {
            return Some(sign.to_owned());
        }
    }
    None
}

/// What a command without parts draws.
pub fn sign(name: &str) -> Option<(String, Sign)> {
    let named = |list: &str| list.split_whitespace().any(|n| n == name);
    if let Some(sign) = find(GREEK, name) {
        return Some((sign, Sign::Letter));
    }
    if let Some(sign) = find(PLAIN, name) {
        return Some((sign, Sign::Plain));
    }
    if let Some(sign) = find(BINARY, name) {
        return Some((sign, Sign::Between));
    }
    if let Some(sign) = find(LARGE, name) {
        return Some((sign, Sign::Large));
    }
    if named(LIMITS) {
        let name = match name {
            "limsup" => "lim sup",
            "liminf" => "lim inf",
            "argmax" => "arg max",
            "argmin" => "arg min",
            other => other,
        };
        return Some((name.to_owned(), Sign::Under));
    }
    named(NAMED).then(|| (name.to_owned(), Sign::Name))
}

fn shifted(table: &str, text: &str) -> Option<String> {
    let all: Vec<char> = table.chars().collect();
    let find = |c: char| {
        let pair = all.as_chunks::<2>().0.iter().find(|[from, _]| *from == c);
        pair.map(|[_, to]| *to)
    };
    text.chars().filter(|c| !c.is_whitespace()).map(find).collect()
}

pub fn raised(text: &str) -> Option<String> {
    shifted(RAISED, text)
}

pub fn lowered(text: &str) -> Option<String> {
    shifted(LOWERED, text)
}

/// A letter of another alphabet, such as `\mathbb{R}`.
pub fn alphabet(style: &str, c: char) -> char {
    match (style, c) {
        ("mathbb", 'C') => 'ℂ',
        ("mathbb", 'H') => 'ℍ',
        ("mathbb", 'N') => 'ℕ',
        ("mathbb", 'P') => 'ℙ',
        ("mathbb", 'Q') => 'ℚ',
        ("mathbb", 'R') => 'ℝ',
        ("mathbb", 'Z') => 'ℤ',
        ("mathcal" | "mathscr", 'B') => 'ℬ',
        ("mathcal" | "mathscr", 'E') => 'ℰ',
        ("mathcal" | "mathscr", 'F') => 'ℱ',
        ("mathcal" | "mathscr", 'H') => 'ℋ',
        ("mathcal" | "mathscr", 'I') => 'ℐ',
        ("mathcal" | "mathscr", 'L') => 'ℒ',
        ("mathcal" | "mathscr", 'M') => 'ℳ',
        ("mathcal" | "mathscr", 'R') => 'ℛ',
        ("mathfrak", 'C') => 'ℭ',
        ("mathfrak", 'H') => 'ℌ',
        ("mathfrak", 'I') => 'ℑ',
        ("mathfrak", 'R') => 'ℜ',
        ("mathfrak", 'Z') => 'ℨ',
        _ => moved(style, c),
    }
}

fn moved(style: &str, c: char) -> char {
    let (upper, lower, digit) = match style {
        "mathbb" => (0x1_D538, 0x1_D552, Some(0x1_D7D8)),
        "mathcal" | "mathscr" => (0x1_D49C, 0x1_D4B6, None),
        "mathfrak" => (0x1_D504, 0x1_D51E, None),
        "mathbf" | "boldsymbol" | "bm" | "textbf" => (0x1_D400, 0x1_D41A, Some(0x1_D7CE)),
        _ => return c,
    };
    let from = |start: u32, first: char| u32::from(c).checked_sub(u32::from(first)).map(|n| start + n);
    let to = match c {
        'A'..='Z' => from(upper, 'A'),
        'a'..='z' => from(lower, 'a'),
        '0'..='9' => digit.and_then(|d| from(d, '0')),
        _ => None,
    };
    to.and_then(char::from_u32).unwrap_or(c)
}
