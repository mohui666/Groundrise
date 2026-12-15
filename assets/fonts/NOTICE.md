# Chinese fallback

CJK-Regular.otf is a subset of [Noto Sans CJK SC Regular 2.004](https://github.com/notofonts/noto-cjk/tree/main/Sans), © 2014–2021 [Adobe](https://www.adobe.com/). The font and this modified subset are distributed under the [SIL Open Font License 1.1](OFL.txt). The license applies to the font.

The regular Simplified Chinese face comes from Ubuntu's `fonts-noto-cjk` package `1:20230817+repack1-3`. The SHA-256 of the original collection is `b76b0433203017ca80401b2ee0dd69350349871c4b19d504c34dbdd80541690a`. HarfBuzz 15.1.0 produced the embedded subset.

```sh
hb-subset NotoSansCJK-Regular.ttc --face-index=2 \
  --unicodes=0020-007E,00A0-00FF,2000-206F,2190-21FF,2460-24FF,25A0-25FF,2700-27BF,3000-303F,3100-312F,4E00-9FFF,FF01-FF65 \
  --no-hinting --name-IDs=0,1,2,3,4,5,6,7,8,9,11,13,14 \
  --layout-features='' --output-file=CJK-Regular.otf
```
