---
title: Rewriting the storefront
owner: the shop team
---

# Rewriting the storefront for Android

The app is **one screen at a time** today, and *every* screen keeps its own copy of the cart. This plan takes that apart: what goes first, what has to stay as it is, and how we know that it works. It replaces the ~~first draft~~ from March; see [the notes](notes.md) and <https://example.org/storefront>, or https://example.org/cart?id=7.

## What goes first

1. Move the cart into `CartStore`, with one place that writes it.
2. Replace the five list screens by one `ProductList`:
   - it asks for a page at a time, and keeps the last three;
   - a row that is not on screen costs nothing, however long the list is, which the present one does not manage at all beyond a few hundred rows;
     - except pictures, which stay for a minute.
3. Turn the old screens off, one after another.

- [x] The cart, with its tests
- [x] Reading prices from `prices.json`
- [ ] The five lists
- [ ] Taking the old ones out

> A price is never worked out on the phone. It is shown as the server has it, down to the last digit.
>
> > Except in the cart, where the sum has to be there before the answer is.

> [!WARNING]
> `CartStore.clear()` cannot be undone.

### How a row is drawn

```kotlin
// One row: its picture, its name and its price.
class ProductRow(private val prices: PriceBook, private val pictures: Pictures) : Row<Product> {
    override fun bind(product: Product, view: RowView) {
        view.name.text = product.name
        view.price.text = prices.of(product, currency = "EUR", rounding = Rounding.HALF_EVEN, locale = view.locale)
        pictures.load(product.picture, into = view.picture, fallback = R.drawable.nothing)  // 42 ms at most
    }
}
```

And from the shell:

```sh
./gradlew :shop:assembleRelease --no-daemon && adb install -r shop/build/outputs/apk/release/shop-release.apk
```

## What it costs

| Screen | Today | After | Who | What is in the way |
| :--- | ---: | ---: | :---: | :--- |
| Home | 1,240 ms | 310 ms | Ines | Nothing any more: the banner is a picture now, and is loaded after the rows. |
| Search | 2,900 ms | 450 ms | Noor | The index is built on the phone. Moving it to the server needs `v3` of the search service, and **that is not there before May**. |
| Cart | 860 ms | 120 ms | Ines, Tomás | Two copies of the cart that do not agree |
| Orders | 4,100 ms | 700 ms | — | See [the orders](https://example.org/orders) |

A small one:

| Key | Does |
|---|---|
| `R` | the text as it is written |
| `Esc` | closes it |

![The home screen, before and after](../shots/home.png)

![A picture from the web](https://example.org/a.png)

---

<details>
<summary>HTML is shown as it is written</summary>
<b onclick="alert(1)">Bold</b>
</details>

#### Notes at the end

Names in other writing: 注文の一覧, Tomás, Ærø. A line that\
ends where it is told to. A note[^1].

[^1]: Measured on a phone from 2021, over a slow connection.
