//! An imported mesh body can carry texture coordinates and a base-colour image (a glTF
//! `baseColorTexture`): `meshes[].corner_uvs` (u, v for each triangle corner, beside
//! `corner_normals`) and `meshes[].texture` (the encoded PNG or JPEG, base64). The body's colour
//! multiplies the image where it is drawn. Older designs need no transformation: a mesh without
//! them is drawn in its colour, as before. The last release reads a design that has them without
//! the two fields, so its textured meshes show in their plain colour there.
