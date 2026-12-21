These are original synthetic PC skin models. Compile source.mdl.txt as an
ASCII MDL using MDLOps for each edition. In the output, exchange name-table
entries 2 and 3 and exchange those two name indices in geometry node headers.
Keep the node order, skin palette, inverse map, bind poses and MDX unchanged.
This puts the cloth and second bone names in a different order from the
geometry traversal without changing the names on the geometry nodes.
