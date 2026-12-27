//! Alles rond de eID: kaartlezer, kaart en aanmelden. De rest van het programma (http, toegelaten
//! websites, instellingen, installatie) staat hierbuiten, zodat andere toestellen er later naast kunnen.

pub mod card;
pub mod diagnose;
pub mod mock;
pub mod parse;
pub mod pcsc;
pub mod reader;
