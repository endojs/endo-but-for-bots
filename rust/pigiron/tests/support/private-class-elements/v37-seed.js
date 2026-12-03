var reply;
const gate = new Promise(resolve => { reply = resolve; });
let conversions = 0, entered = 0;
async function build() {
    let saved;
    const key = Symbol('method');
    try {
        class Old {
            [((conversions += 1), 'first')] = 7;
            [await gate] = 11;
            [key] = () => this.first + this[29];
            static { saved = this; entered++; throw 3; }
            static later = ++entered;
        }
    } catch (e) {
        const value = new saved();
        out(new Uint8Array([conversions, entered, value.first, value[29], value[key](), e]));
    }
}
build();
