<div align="center">

![GMOD Model maker](images/banner.svg)

[![Релиз](https://img.shields.io/github/v/release/Dan1il-code/GMOD_Model_maker_rust?label=%D1%80%D0%B5%D0%BB%D0%B8%D0%B7&color=46a0ff)](https://github.com/Dan1il-code/GMOD_Model_maker_rust/releases/latest)
[![Скачивания](https://img.shields.io/github/downloads/Dan1il-code/GMOD_Model_maker_rust/total?label=%D1%81%D0%BA%D0%B0%D1%87%D0%B8%D0%B2%D0%B0%D0%BD%D0%B8%D1%8F&color=5ac878)](https://github.com/Dan1il-code/GMOD_Model_maker_rust/releases)
![Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)
![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4)

**Из `.smd` в модель для Garry's Mod за одну кнопку, со встроенным редактором и ИИ.**

[⬇️ Скачать](https://github.com/Dan1il-code/GMOD_Model_maker_rust/releases/latest) · [🚀 Быстрый старт](#-быстрый-старт) · [🤖 AI Model Maker](#-ai-model-maker) · [🇬🇧 English](#-english)

![Модель в игре](images/ingame.png)

</div>

## ✨ Возможности

| | |
|---|---|
| 📦 **Компиляция** | Предметы, рэгдоллы, анимированные модели и оружие |
| 🔍 **Автоподбор** | Папка игры, коллизия и текстуры находятся сами |
| 📏 **Размер** | Подгонка под рост игрока, сдвиг, поворот, масштаб |
| ✂️ **Too many verts** | Слишком подробная модель делится на части |
| 📁 **Addons** | Готовая модель сразу переносится в аддон |
| 🧊 **Редактор** | Кубы, цилиндры, конусы, сферы и клавиши как в Blender |
| 🔄 **Обновления** | Новые версии скачиваются из релизов сами |
| 🌍 **Языки** | Русский и английский |

## 🚀 Быстрый старт

1. Скачайте `GMOD.Model.maker.exe` из [последнего релиза](https://github.com/Dan1il-code/GMOD_Model_maker_rust/releases/latest).
2. Перетащите `.smd` в окно программы.
3. Укажите название и тип модели.
4. Нажмите **«Создать модель»**.
5. Вставьте в консоль игры команду `gm_spawn ...` (кнопка **«Копировать команду»**).

> [!NOTE]
> Нужен установленный Garry's Mod. Программа не подписана, поэтому Windows может показать предупреждение SmartScreen.

## 🤖 AI Model Maker

Опишите предмет словами, например *«деревянный стул»*, и нейросеть соберёт его из фигур прямо на экране. Модель можно попросить изменить, а ИИ умеет перепроверять свою работу.

| Бесплатные | Платные |
|---|---|
| Ollama (локально) | Claude |
| OpenRouter `:free` | ChatGPT |
| Gemini, Groq, Mistral (бесплатный тариф) | DeepSeek |
| Свой адрес | OpenRouter, свой адрес |

> [!IMPORTANT]
> Для облачных сервисов нужен свой API-ключ. Он хранится на вашем компьютере обычным текстом в `%APPDATA%`, никому не отправляйте эти файлы. Лимиты и условия бесплатных тарифов могут меняться.

## 🎬 Анимации

Имена SMD-файлов подсказывают программе, что это за действие:

| Тип | Имена файлов |
|---|---|
| Оружие | `idle`, `draw`, `reload`, `fire` |
| NPC-модель | `idle`, `walk`, `run` |

Персонажу нужен скелет и коллизия, привязанная к костям. NPC получается без искусственного интеллекта.

## ⚙️ Как это работает

![Схема работы](images/flow.svg)

## 🛠️ Сборка из исходников

```bat
git clone https://github.com/Dan1il-code/GMOD_Model_maker_rust.git
cd GMOD_Model_maker_rust
build.bat
```

Понадобится [Rust](https://rustup.rs).

## 🐞 Нашли ошибку?

Напишите в [Issues](https://github.com/Dan1il-code/GMOD_Model_maker_rust/issues) и приложите текст из журнала компиляции.

## 🇬🇧 English

**GMOD Model maker** compiles `.smd` files into Garry's Mod models. It has a built-in primitive editor, an AI model generator (local or cloud), animation support, auto-update and an English interface. Download the `.exe` from [Releases](https://github.com/Dan1il-code/GMOD_Model_maker_rust/releases/latest).

## 👥 Авторы

[Dan1il-code](https://github.com/Dan1il-code). Код написан с помощью Claude (Anthropic).
